//! The window's graphics backend at the start (the core's `applog::desktop_start` decides): the
//! order to try them in, the GPU start record kept as each gets further (from before the backend's
//! driver is loaded), the app started again on the next backend after a crash before the first
//! frame (a panic, or a crash in a driver) or a hang there (a watch on a thread of its own ends a
//! step of the start that keeps the window's thread too long), and a message when none can start
//! or each has stopped a start in turn, naming the log to send (written then) and offering its
//! folder. The GPUs listed before the window opens (on Windows) are watched the same way: a start
//! that stopped listing them is followed by starts of the same build that list none.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use tooncraft_core::applog::{
    self,
    desktop_start::{self, Stage, Start, System},
};
use wgpu::Backend;

/// The argument a start made again after a crash is given: how many backends were tried.
const TRIED_ARG: &str = "--gpu-tried=";

/// For tests: backends (by name, as `Vulkan,Dx12`) whose device is refused as if it couldn't be
/// made, and those that crash (a panic) once made, before their first frame.
const FAIL_ENV: &str = "TOONCRAFT_TEST_GPU_FAIL";
const CRASH_ENV: &str = "TOONCRAFT_TEST_GPU_CRASH";
/// For tests: the hang bound in ms in place of the core's, and a file the command line of a start
/// again is written to in place of starting it.
const HANG_ENV: &str = "TOONCRAFT_TEST_HANG_MS";
const AGAIN_ENV: &str = "TOONCRAFT_TEST_START_AGAIN";
/// The exit code of a start ended for hanging.
const HUNG_EXIT: u32 = 3;
/// What [`STARTING`] says while the GPUs are listed (no backend is being started).
const LISTING: usize = usize::MAX;

/// The backends in the order to try them, and the key the record is kept with.
pub struct Plan {
    pub order: Vec<Backend>,
    key: String,
}

/// The backend being started (its index in the order, plus one) while it has shown no frame
/// ([`LISTING`] while the GPUs are listed); 0 once it has, or before any.
static STARTING: AtomicUsize = AtomicUsize::new(0);

/// The command line that starts the app again on the next backend, made as each backend is tried
/// (UTF-16, ending in a nul): a crash in a driver may happen holding the memory's lock, so nothing
/// is made as it is used.
static AGAIN: Mutex<Vec<u16>> = Mutex::new(Vec::new());

/// The backend being started has its device made (its first frame not yet shown).
static MADE: AtomicBool = AtomicBool::new(false);
/// A frame has been shown: the start is over, and its watch ends.
static SHOWN: AtomicBool = AtomicBool::new(false);
/// When the step of the start under way on the window's thread began (ms on [`clock_ms`]'s
/// clock), 0 while none is.
static STEP_BEGAN: AtomicU64 = AtomicU64::new(0);
/// What the log says if the start hangs, made as each backend is tried (making the device, then
/// drawing its first frame): nothing is made as it is used, as for [`AGAIN`].
static HANG_TEXT: Mutex<[String; 2]> = Mutex::new([String::new(), String::new()]);

/// The plan for this start, made once.
static PLAN: OnceLock<Plan> = OnceLock::new();

/// The plan for this start (made once): on Windows on x86, the GPUs Direct3D 12 lists say which
/// one draws (an Intel integrated one starts on Direct3D 12) and its driver.
pub fn plan() -> &'static Plan {
    PLAN.get_or_init(|| {
        let system = System::this();
        let build = this_build();
        let gpus: Vec<wgpu::AdapterInfo> = if system == System::Windows {
            let listing = format!("{} {build}", env!("TOONCRAFT_VERSION"));
            listed(applog::log_folder().as_deref(), &listing, || {
                let mut desc = wgpu::InstanceDescriptor::new_without_display_handle();
                desc.backends = wgpu::Backends::DX12;
                let instance = wgpu::Instance::new(desc);
                pollster::block_on(instance.enumerate_adapters(wgpu::Backends::DX12))
                    .iter()
                    .map(wgpu::Adapter::get_info)
                    .collect()
            })
        } else {
            Vec::new()
        };
        let kinds: Vec<_> = gpus.iter().map(|g| (g.vendor, g.device_type)).collect();
        let picked = desktop_start::picked_gpu(&kinds);
        let gpu = gpus.iter().find(|g| Some((g.vendor, g.device_type)) == picked);
        let order = order_for(system, picked);
        if let Some(g) = gpu {
            log::info!(
                "the GPU to draw with is {} (vendor {:#06x}, driver {}): the backends in the order {order:?}",
                g.name,
                g.vendor,
                g.driver_info
            );
        }
        let driver = gpu.map_or("", |g| g.driver_info.as_str());
        let key = desktop_start::record_key(env!("TOONCRAFT_VERSION"), &build, driver);
        Plan { order, key }
    })
}

/// The GPUs `list` lists (Direct3D 12's, on Windows) for this build, `build`. Listing them loads
/// each one's driver before the window opens: the first thing at the start that may crash or hang
/// in one. So the listing's record beside the logs (in `dir`) says it is under way first, and it is
/// watched for a hang as the window's start is (the app started again as it was, then). A start of
/// this build that stopped there leaves the record saying so, and the starts of the same build
/// after it list none (the backends then go in the order for a GPU not known).
fn listed(dir: Option<&Path>, build: &str, list: impl FnOnce() -> Vec<wgpu::AdapterInfo>) -> Vec<wgpu::AdapterInfo> {
    let path = dir.map(|d| d.join(desktop_start::GPU_LIST_RECORD));
    let record = path.as_ref().and_then(|p| std::fs::read_to_string(p).ok()).unwrap_or_default();
    if !desktop_start::list_gpus(&record, build) {
        log::warn!("the GPUs aren't listed: a start of this build stopped as it listed them");
        return Vec::new();
    }
    let keep = |text: String| {
        if let Some(p) = &path
            && let Err(e) = std::fs::write(p, text)
        {
            log::warn!("the GPU listing's record: {e}");
        }
    };
    keep(desktop_start::listing_text(build));
    // a crash or hang as they are listed starts the app again as it was started (listing none)
    if let Ok(mut line) = AGAIN.lock() {
        *line = command_line(&args_as_given());
    }
    if let Ok(mut texts) = HANG_TEXT.lock() {
        *texts = [desktop_start::list_hang_words(hang_bound_ms().div_ceil(1000)), String::new()];
    }
    MADE.store(false, Ordering::Release);
    STARTING.store(LISTING, Ordering::Release);
    watch_for_hangs();
    let gpus = {
        let _step = Step::begin();
        list()
    };
    STARTING.store(0, Ordering::Release);
    keep(desktop_start::listed_text(build));
    gpus
}

/// The backends to try on `system` drawing with `picked`, of those this build has.
fn order_for(system: System, picked: Option<(u32, wgpu::DeviceType)>) -> Vec<Backend> {
    desktop_start::only_built(desktop_start::backend_order(system, picked), wgpu::Instance::enabled_backend_features())
}

/// This app file, as a number of its own (its size and when it was written): a nightly keeps the
/// version of the release before.
fn this_build() -> String {
    let stamp = std::env::current_exe().and_then(std::fs::metadata).ok().map(|m| {
        let at = m.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok());
        format!("{}-{}", m.len(), at.map_or(0, |d| d.as_secs()))
    });
    stamp.unwrap_or_default()
}

/// How many backends a start made again after a crash had tried (its argument); none for a start
/// of the person's.
fn tried() -> Option<usize> {
    std::env::args().skip(1).find_map(|a| a.strip_prefix(TRIED_ARG).and_then(|n| n.parse().ok()))
}

/// The backend to start from, of the plan's order (the record left by the run before read for
/// it); none when every one was tried and crashed. When each has stopped a start in turn, the
/// person is told where the log to send is (written beside the logs in `dir`) first, and the
/// start goes on from the first.
pub fn first(plan: &Plan, dir: &Path) -> Option<usize> {
    let record = record_path().and_then(|p| std::fs::read_to_string(p).ok()).unwrap_or_default();
    match desktop_start::start_at(&record, &plan.key, &plan.order, tried()) {
        Start::At(index, why) => {
            if let Some(why) = why {
                log::warn!("{why}");
            }
            Some(index)
        }
        Start::AllStopped(why) => {
            log::error!("{why}");
            log::logger().flush();
            tell(dir, desktop_start::all_stopped_text);
            Some(0)
        }
        Start::NoneLeft => None,
    }
}

fn record_path() -> Option<std::path::PathBuf> {
    tooncraft_core::applog::log_folder().map(|d| d.join(tooncraft_core::applog::GPU_START_RECORD))
}

fn keep(stage: Stage, index: usize, name: &str) {
    let plan = plan();
    let Some(backend) = plan.order.get(index) else { return };
    let Some(path) = record_path() else { return };
    // (not written whole: a record cut short by a crash still says it was being written)
    if let Err(e) = std::fs::write(path, desktop_start::record_text(stage, *backend, name, &plan.key)) {
        log::warn!("the GPU start record: {e}");
    }
}

/// Backend `index` of the plan's order is tried and its instance made by `make`: loading the
/// backend's driver as the instance is made (Vulkan's loader with the layers other programs add to
/// it, an OpenGL driver) is the first thing that may crash or hang, so it comes after the record
/// says the backend is trying, and the app starts again on the next if it goes down there. An
/// error if a test refuses the backend.
pub fn instance_for(
    index: usize,
    backend: Backend,
    make: impl FnOnce() -> wgpu::Instance,
) -> Result<wgpu::Instance, String> {
    trying(index, backend)?;
    Ok(make())
}

/// Backend `index` of the plan's order is about to make the window's device: kept as trying, and
/// the app starts again on the next if it crashes or hangs before its first frame. An error if a
/// test refuses it.
pub fn trying(index: usize, backend: Backend) -> Result<(), String> {
    log::info!("trying graphics backend {backend:?}");
    keep(Stage::Trying, index, "");
    MADE.store(false, Ordering::Release);
    STARTING.store(index + 1, Ordering::Release);
    let again = command_line(&args_again(index + 1));
    if let Ok(mut line) = AGAIN.lock() {
        *line = again;
    }
    let secs = hang_bound_ms().div_ceil(1000);
    if let Ok(mut text) = HANG_TEXT.lock() {
        *text = [false, true].map(|made| desktop_start::hang_words(backend, made, secs));
    }
    watch_for_hangs();
    if named_in(FAIL_ENV, backend) {
        return Err("refused for a test".to_owned());
    }
    Ok(())
}

/// The device of backend `index` is made, on the GPU `gpu`.
/// (A test may ask it to crash here.)
#[allow(clippy::panic)]
pub fn made(index: usize, gpu: &wgpu::AdapterInfo) {
    keep(Stage::Made, index, &gpu.name);
    MADE.store(true, Ordering::Release);
    if named_in(CRASH_ENV, gpu.backend) {
        panic!("a test's crash on {:?} before its first frame", gpu.backend);
    }
}

/// The device of backend `index` has shown a frame: the start is over.
pub fn drew(index: usize, gpu: &wgpu::AdapterInfo) {
    STARTING.store(0, Ordering::Release);
    SHOWN.store(true, Ordering::Release);
    keep(Stage::Drew, index, &gpu.name);
}

/// Milliseconds on the start's watch's clock, from 1 (0 says no step is under way).
fn clock_ms() -> u64 {
    static AT: OnceLock<Instant> = OnceLock::new();
    u64::try_from(AT.get_or_init(Instant::now).elapsed().as_millis()).unwrap_or(u64::MAX).saturating_add(1)
}

/// How long a step of the start may keep the window's thread (a test may say less).
fn hang_bound_ms() -> u64 {
    std::env::var(HANG_ENV).ok().and_then(|v| v.parse().ok()).unwrap_or(desktop_start::HANG_MS)
}

/// A step of the window's start under way on its thread (a backend's device being made, its first
/// frame being drawn): watched for a hang while it lasts. Time the window's thread spends waiting
/// for the system between steps (a window minimised as it opens) is no part of one.
pub struct Step(());

impl Step {
    pub fn begin() -> Step {
        STEP_BEGAN.store(clock_ms(), Ordering::Release);
        Step(())
    }
}

impl Drop for Step {
    fn drop(&mut self) {
        STEP_BEGAN.store(0, Ordering::Release);
    }
}

/// Starts the start's watch (once), on a thread of its own: a step of it that keeps the window's
/// thread past the bound while a backend is being started is a hang, which is written to the log;
/// the app starts again on the next backend and this one ends. It ends once a frame is shown.
fn watch_for_hangs() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        let bound = hang_bound_ms();
        let look = Duration::from_millis((bound / 20).clamp(10, 250));
        let spawned = std::thread::Builder::new().name("start watch".into()).spawn(move || {
            while !SHOWN.load(Ordering::Acquire) {
                std::thread::sleep(look);
                let began = STEP_BEGAN.load(Ordering::Acquire);
                if STARTING.load(Ordering::Acquire) != 0 && desktop_start::hung(began, clock_ms(), bound) {
                    hung();
                }
            }
        });
        if let Err(e) = spawned {
            log::warn!("the start isn't watched for a hang: {e}");
        }
    });
}

/// The start hung: said in the log (straight to its file, taking no lock the window's thread may
/// hold), the app started again on the next backend, and this run ended.
fn hung() {
    let made = MADE.load(Ordering::Acquire);
    if let Ok(texts) = HANG_TEXT.try_lock()
        && let Some(text) = texts.get(usize::from(made))
    {
        crate::crash::hung(text);
    }
    crashed();
    end_now();
}

/// Ends this run at once, as it is: nothing it holds is waited for.
#[cfg(windows)]
#[allow(unsafe_code)]
fn end_now() {
    use windows::Win32::System::Threading::{GetCurrentProcess, TerminateProcess};
    // SAFETY: this process, ended with a code of its own
    let _ = unsafe { TerminateProcess(GetCurrentProcess(), HUNG_EXIT) };
}

/// Ends this run at once, as it is: nothing it holds is waited for.
#[cfg(unix)]
#[allow(unsafe_code)]
fn end_now() {
    // SAFETY: ends the process without running anything of its own (no lock is taken)
    unsafe { libc::_exit(HUNG_EXIT as libc::c_int) };
}

#[cfg(not(any(windows, unix)))]
fn end_now() {
    std::process::exit(HUNG_EXIT as i32);
}

fn named_in(var: &str, backend: Backend) -> bool {
    std::env::var(var).is_ok_and(|v| v.split(',').any(|n| n.trim().eq_ignore_ascii_case(&format!("{backend:?}"))))
}

/// The app's arguments as this start was given them, its own path first.
fn args_as_given() -> Vec<String> {
    let exe = std::env::current_exe().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
    std::iter::once(exe).chain(std::env::args().skip(1)).collect()
}

/// The app's arguments for a start again after `tried` backends: its own (a project or picture to
/// open), without a start's count before.
fn args_again(tried: usize) -> Vec<String> {
    let exe = std::env::current_exe().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
    let own = std::env::args().skip(1).filter(|a| !a.starts_with(TRIED_ARG));
    std::iter::once(exe).chain(own).chain([format!("{TRIED_ARG}{tried}")]).collect()
}

/// `args` as a Windows command line (each quoted, as programs read them back), UTF-16, ending in a
/// nul.
fn command_line(args: &[String]) -> Vec<u16> {
    let mut line = String::new();
    for arg in args {
        if !line.is_empty() {
            line.push(' ');
        }
        line.push('"');
        let mut slashes = 0;
        for c in arg.chars() {
            match c {
                '\\' => slashes += 1,
                '"' => {
                    line.extend(std::iter::repeat_n('\\', slashes * 2 + 1));
                    slashes = 0;
                }
                _ => {
                    line.extend(std::iter::repeat_n('\\', slashes));
                    slashes = 0;
                }
            }
            if c != '\\' {
                line.push(c);
            }
        }
        line.extend(std::iter::repeat_n('\\', slashes * 2));
        line.push('"');
    }
    line.encode_utf16().chain(std::iter::once(0)).collect()
}

/// A crash (a panic, or one in native code) before the first frame: the app is started again on
/// the next backend (once a crash). Takes no memory on Windows.
pub fn crashed() {
    let tried = STARTING.swap(0, Ordering::AcqRel);
    if tried == 0 {
        return;
    }
    let Ok(mut line) = AGAIN.try_lock() else { return };
    if line.is_empty() {
        return;
    }
    start_again(&mut line, tried);
}

/// For tests: the command line of a start again written to the file the test names, in place of
/// starting it; whether it was.
fn start_again_for_a_test(line: &str) -> bool {
    let Some(path) = std::env::var_os(AGAIN_ENV) else { return false };
    let _ = std::fs::write(path, line);
    true
}

#[cfg(windows)]
#[allow(unsafe_code)]
fn start_again(line: &mut [u16], tried: usize) {
    if std::env::var_os(AGAIN_ENV).is_some() {
        start_again_for_a_test(&String::from_utf16_lossy(line.strip_suffix(&[0]).unwrap_or(line)));
        return;
    }
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Threading::{
        CreateProcessW, PROCESS_CREATION_FLAGS, PROCESS_INFORMATION, STARTUPINFOW,
    };
    use windows::core::{PCWSTR, PWSTR};
    let info =
        STARTUPINFOW { cb: u32::try_from(std::mem::size_of::<STARTUPINFOW>()).unwrap_or(0), ..Default::default() };
    let mut process = PROCESS_INFORMATION::default();
    // SAFETY: a command line ending in a nul that the call may write into, and the two structures
    // it reads and fills
    let started = unsafe {
        CreateProcessW(
            PCWSTR::null(),
            Some(PWSTR(line.as_mut_ptr())),
            None,
            None,
            false,
            PROCESS_CREATION_FLAGS(0),
            None,
            PCWSTR::null(),
            &info,
            &mut process,
        )
    };
    if started.is_ok() {
        // SAFETY: the handles the call gave, closed once
        unsafe {
            let _ = CloseHandle(process.hProcess);
            let _ = CloseHandle(process.hThread);
        }
        crate::crash::told(if tried == LISTING {
            "the app started again, its GPUs not listed"
        } else {
            "the app started again on the next graphics backend"
        });
    }
}

#[cfg(not(windows))]
fn start_again(line: &mut [u16], tried: usize) {
    if start_again_for_a_test(&String::from_utf16_lossy(line.strip_suffix(&[0]).unwrap_or(line))) {
        return;
    }
    let args = if tried == LISTING { args_as_given() } else { args_again(tried) };
    if let Some((exe, rest)) = args.split_first()
        && std::process::Command::new(exe).args(rest).spawn().is_ok()
    {
        log::warn!("the app started again on the next graphics backend");
    }
}

/// Says no backend could start the window (`why`) in the system's own message box (no GPU needed)
/// and waits for the person's answer: the log to send is written first beside the logs in `dir`
/// and named by its full path, and its folder is shown if they ask. Nothing in it panics.
pub fn tell_none(why: &str, dir: &Path) {
    // nothing is being started any more: a crash from here on starts no other backend
    STARTING.store(0, Ordering::Release);
    log::error!("no graphics backend could start the window: {why}");
    log::logger().flush();
    tell(dir, |log| desktop_start::no_gpu_text(why, log));
}

/// Shows the message `text` makes of the log to send's path in the system's message box (no GPU
/// needed), the log written first beside the logs in `dir`, and shows its folder if the person
/// asks.
fn tell(dir: &Path, text: impl Fn(&str) -> String) {
    let (said, log) = said_with(dir, text);
    log::logger().flush();
    if ask(&said) {
        log::info!("the log to send shown in its folder");
        if let Err(e) = crate::logfile::reveal_command(&log).spawn() {
            log::warn!("showing the log to send in its folder: {e}");
        }
    }
}

/// What the message says when no backend could start the window (`why`), and the log it names:
/// the log to send, written first (see [`log_to_send`]).
#[cfg(test)]
fn none_said(why: &str, dir: &Path) -> (String, PathBuf) {
    said_with(dir, |log| desktop_start::no_gpu_text(why, log))
}

/// The message `text` makes of the log to send's path, and that log, written first (see
/// [`log_to_send`]).
fn said_with(dir: &Path, text: impl Fn(&str) -> String) -> (String, PathBuf) {
    let log = log_to_send(dir);
    (text(&log.display().to_string()), log)
}

/// The log to send when the app can't start: the log to share (both runs', see the core's
/// `applog::share`) written into `dir`, the logs' folder, as `tooncraft-log.txt`; this run's log
/// there where it couldn't be.
fn log_to_send(dir: &Path) -> PathBuf {
    let shared = dir.join(applog::SHARED_LOG_FILE);
    match std::panic::catch_unwind(|| applog::write_shared_log(dir, &shared)) {
        Ok(Ok(())) => shared,
        Ok(Err(e)) => {
            log::warn!("the log to send: {e}");
            dir.join(applog::LOG_FILE)
        }
        Err(_) => dir.join(applog::LOG_FILE),
    }
}

/// Shows `text` in the system's message box, with Yes and No; whether Yes was picked.
#[cfg(windows)]
#[allow(unsafe_code)]
fn ask(text: &str) -> bool {
    use windows::Win32::UI::WindowsAndMessaging::{IDYES, MB_ICONERROR, MB_SETFOREGROUND, MB_YESNO, MessageBoxW};
    use windows::core::PCWSTR;
    // (a nul inside would end the text early)
    let wide = |s: &str| s.encode_utf16().filter(|&c| c != 0).chain(std::iter::once(0)).collect::<Vec<u16>>();
    let (text, title) = (wide(text), wide("ToonCraft"));
    // SAFETY: two strings ending in a nul, kept while the box shows; no window owns it
    let answer = unsafe {
        MessageBoxW(None, PCWSTR(text.as_ptr()), PCWSTR(title.as_ptr()), MB_YESNO | MB_ICONERROR | MB_SETFOREGROUND)
    };
    answer == IDYES
}

/// Shows `text` in the system's message box, with Yes and No; whether Yes was picked.
#[cfg(not(windows))]
fn ask(text: &str) -> bool {
    rfd::MessageDialog::new()
        .set_level(rfd::MessageLevel::Error)
        .set_title("ToonCraft")
        .set_description(text)
        .set_buttons(rfd::MessageButtons::YesNo)
        .show()
        == rfd::MessageDialogResult::Yes
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(args: &[&str]) -> String {
        let wide = command_line(&args.iter().map(|a| (*a).to_owned()).collect::<Vec<_>>());
        String::from_utf16(wide.strip_suffix(&[0]).unwrap_or_default()).unwrap_or_default()
    }

    #[test]
    fn the_command_line_quotes_each_argument() {
        assert_eq!(
            line(&["C:\\Program Files\\ToonCraft\\tooncraft.exe", "--gpu-tried=1"]),
            "\"C:\\Program Files\\ToonCraft\\tooncraft.exe\" \"--gpu-tried=1\""
        );
        // a quote inside, and slashes before the closing quote, doubled as programs read them back
        assert_eq!(line(&["a \"b\"", "C:\\dir\\"]), "\"a \\\"b\\\"\" \"C:\\dir\\\\\"");
        assert_eq!(line(&["x\\\\\"y"]), "\"x\\\\\\\\\\\"y\"");
        assert_eq!(command_line(&[]), [0]);
    }

    /// The order lists only backends this build can make; on Windows and Linux OpenGL is one of
    /// them (the try left where Vulkan and Direct3D 12 can't start).
    #[test]
    fn the_order_lists_only_backends_this_build_can_make() {
        use wgpu::DeviceType::{DiscreteGpu, IntegratedGpu};
        let built = wgpu::Instance::enabled_backend_features();
        let gpus = [None, Some((0x10de, DiscreteGpu)), Some((desktop_start::INTEL, IntegratedGpu))];
        for picked in gpus {
            let order = order_for(System::this(), picked);
            assert!(!order.is_empty(), "{picked:?}");
            assert!(order.iter().all(|&b| built.contains(wgpu::Backends::from(b))), "{order:?} of {built:?}");
            if System::this() != System::Mac {
                assert!(order.contains(&Backend::Gl), "{order:?}");
            }
        }
    }

    /// When no backend can start, the log to send is written beside the logs with both runs' in
    /// it, and the message names it by its full path; where it can't be written, this run's log is
    /// named instead.
    #[test]
    fn the_message_names_the_log_to_send_written_beside_the_logs() {
        let dir = std::env::temp_dir().join(format!("tooncraft-no-gpu-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let logs = dir.join("ToonCraft");
        std::fs::create_dir_all(&logs).unwrap();
        std::fs::write(logs.join(applog::PREVIOUS_LOG_FILE), "[2026-12-05T09:00:00Z INFO  runs] the app closed\n")
            .unwrap();
        std::fs::write(
            logs.join(applog::LOG_FILE),
            "[2026-12-06T10:00:00Z ERROR tooncraft_desktop::gpu_start] no graphics backend could start the window\n",
        )
        .unwrap();
        let (said, log) = none_said("no GPU", &logs);
        assert_eq!(log, logs.join("tooncraft-log.txt"));
        assert!(said.starts_with("ToonCraft couldn't start its graphics on this computer (no GPU)."), "{said}");
        assert!(said.contains(&format!(":\n\n{}\n\nOpen the folder it's in?", log.display())), "{said}");
        assert!(log.is_absolute());
        // both runs' logs in it, this run's first
        let text = std::fs::read_to_string(&log).unwrap();
        let this = text.find("===== This run (tooncraft.log) =====\n[2026-12-06T10:00:00Z ERROR").unwrap();
        let before = text.find("===== The run before (tooncraft.previous.log) =====\n[2026-12-05T09").unwrap();
        assert!(this < before, "{text}");
        // where it can't be written (a file where the logs' folder would be): this run's log named
        let blocked = dir.join("a-file");
        std::fs::write(&blocked, b"x").unwrap();
        let (said, log) = none_said("no GPU", &blocked);
        assert_eq!(log, blocked.join("tooncraft.log"));
        assert!(said.contains(&log.display().to_string()), "{said}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The child's side of the next tests, in the folder it is given (its logs' folder) with a plan
    /// of its own (no GPU listed): `hang`, a step of the start that never ends; `quick`, one that
    /// ends in time, then the window's thread idle past the bound (as with a window minimised as it
    /// opens); `order`, the record read as the backend's instance is made.
    #[test]
    fn start_child() {
        let Ok(dir) = std::env::var("TOONCRAFT_START_CHILD") else { return };
        let dir = PathBuf::from(dir);
        let log = std::fs::File::create(dir.join("child.log")).unwrap();
        crate::crash::watch(&log);
        applog::log_kept_in(&dir);
        let order = vec![Backend::Vulkan, Backend::Dx12, Backend::Gl];
        let _ = PLAN.set(Plan { order, key: "a test's plan".to_owned() });
        match std::env::var("TOONCRAFT_START_CHILD_DOES").as_deref() {
            Ok("hang") => {
                let _step = Step::begin();
                trying(0, Backend::Vulkan).unwrap();
                // a driver that never returns (the test would end the child after a minute)
                std::thread::sleep(Duration::from_secs(60));
            }
            Ok("quick") => {
                {
                    let _step = Step::begin();
                    trying(1, Backend::Dx12).unwrap();
                    std::thread::sleep(Duration::from_millis(100));
                }
                std::thread::sleep(Duration::from_millis(1500));
            }
            Ok("list_hang") => {
                // a driver that never returns as the GPUs are listed
                listed(Some(&dir), "a build", || {
                    std::thread::sleep(Duration::from_secs(60));
                    Vec::new()
                });
            }
            Ok("list") => {
                std::fs::write(dir.join(desktop_start::GPU_LIST_RECORD), desktop_start::listing_text("a build before"))
                    .unwrap();
                listed(Some(&dir), "a build", || {
                    std::fs::write(dir.join("listed.txt"), "listed").unwrap();
                    Vec::new()
                });
            }
            Ok("order") => {
                let instance = instance_for(2, Backend::Gl, || {
                    let record = std::fs::read_to_string(dir.join(applog::GPU_START_RECORD)).unwrap_or_default();
                    std::fs::write(dir.join("seen.txt"), record).unwrap();
                    let mut desc = wgpu::InstanceDescriptor::new_without_display_handle();
                    desc.backends = wgpu::Backends::empty();
                    wgpu::Instance::new(desc)
                });
                assert!(instance.is_ok());
            }
            _ => {}
        }
    }

    /// Runs [`start_child`] doing `does` in a fresh folder, with a hang bound of 300 ms and a start
    /// again written to a file: its exit code, how long it ran, and the folder.
    fn run_child(does: &str) -> (Option<i32>, Duration, PathBuf) {
        let dir = std::env::temp_dir().join(format!("tooncraft-start-{does}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let started = Instant::now();
        let out = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["gpu_start::tests::start_child", "--exact", "--nocapture", "--test-threads", "1"])
            .env("TOONCRAFT_START_CHILD", &dir)
            .env("TOONCRAFT_START_CHILD_DOES", does)
            .env(HANG_ENV, "300")
            .env(AGAIN_ENV, dir.join("again.txt"))
            .output()
            .unwrap();
        (out.status.code(), started.elapsed(), dir)
    }

    /// A start that hangs as a backend's device is made is ended by the start's watch soon after
    /// the bound (here 300 ms; never the child's own minute), its hang written to the log as how
    /// the run ended, the record left saying the backend was trying, and the app started again on
    /// the next backend.
    #[test]
    fn a_start_that_hangs_is_ended_and_started_again_on_the_next_backend() {
        let (code, took, dir) = run_child("hang");
        assert_eq!(code, Some(HUNG_EXIT as i32), "ended by the watch");
        assert!(took < Duration::from_secs(20), "{took:?}");
        let again = std::fs::read_to_string(dir.join("again.txt")).unwrap();
        assert!(again.ends_with("\"--gpu-tried=1\""), "{again}");
        let log = std::fs::read_to_string(dir.join("child.log")).unwrap();
        assert!(log.contains("the start hung on Vulkan for 1 s (making its device)"), "{log}");
        assert!(
            applog::run_end(Some(&log)).starts_with("it crashed: the start hung on Vulkan for 1 s"),
            "the next run's log says how it ended: {log}"
        );
        let record = std::fs::read_to_string(dir.join(applog::GPU_START_RECORD)).unwrap();
        assert!(record.starts_with("Vulkan trying\n"), "{record}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A start that hangs as it lists the GPUs (before the window opens) is ended soon after the
    /// bound, its hang written to the log as how the run ended, the listing's record left saying it
    /// was listing them, and the app started again as it was started (no backend counted tried).
    #[test]
    fn a_start_that_hangs_listing_the_gpus_is_ended_and_started_again_as_it_was() {
        let (code, took, dir) = run_child("list_hang");
        assert_eq!(code, Some(HUNG_EXIT as i32), "ended by the watch");
        assert!(took < Duration::from_secs(20), "{took:?}");
        let again = std::fs::read_to_string(dir.join("again.txt")).unwrap();
        assert!(again.contains("gpu_start::tests::start_child") && !again.contains(TRIED_ARG), "{again}");
        let log = std::fs::read_to_string(dir.join("child.log")).unwrap();
        assert!(
            applog::run_end(Some(&log)).starts_with("it crashed: the start hung for 1 s listing the GPUs"),
            "the next run's log says how it ended: {log}"
        );
        let record = std::fs::read_to_string(dir.join(desktop_start::GPU_LIST_RECORD)).unwrap();
        assert_eq!(record, desktop_start::listing_text("a build"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The start after one that stopped listing the GPUs lists none (nor touches the record), so
    /// the same driver can't stop it again; a start of another build lists them, its record then
    /// saying it did, with nothing started again.
    #[test]
    fn the_gpus_are_listed_again_only_by_another_build() {
        let dir = std::env::temp_dir().join(format!("tooncraft-start-listed-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let record = dir.join(desktop_start::GPU_LIST_RECORD);
        std::fs::write(&record, desktop_start::listing_text("a build")).unwrap();
        let gpus = listed(Some(&dir), "a build", || panic!("listed by the build that stopped listing them"));
        assert!(gpus.is_empty());
        assert_eq!(std::fs::read_to_string(&record).unwrap(), desktop_start::listing_text("a build"));
        let _ = std::fs::remove_dir_all(&dir);
        let (code, _, dir) = run_child("list");
        assert_eq!(code, Some(0));
        assert_eq!(std::fs::read_to_string(dir.join("listed.txt")).unwrap(), "listed");
        let record = std::fs::read_to_string(dir.join(desktop_start::GPU_LIST_RECORD)).unwrap();
        assert_eq!(record, desktop_start::listed_text("a build"));
        assert!(!dir.join("again.txt").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A step that ends within the bound is no hang, nor is the window's thread waiting between
    /// steps past it: the child ends as it would, nothing started again.
    #[test]
    fn a_start_that_waits_between_its_steps_is_left_alone() {
        let (code, took, dir) = run_child("quick");
        assert_eq!(code, Some(0));
        assert!(took >= Duration::from_millis(1600), "{took:?}");
        assert!(!dir.join("again.txt").exists());
        let log = std::fs::read_to_string(dir.join("child.log")).unwrap_or_default();
        assert!(!log.contains("hung"), "{log}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The record says a backend is trying before its instance is made (Vulkan's loader and its
    /// layers, an OpenGL driver: the first things that may take the app down).
    #[test]
    fn the_record_says_trying_before_the_backends_driver_is_loaded() {
        let (code, _, dir) = run_child("order");
        assert_eq!(code, Some(0));
        let seen = std::fs::read_to_string(dir.join("seen.txt")).unwrap();
        assert!(seen.starts_with("Gl trying\n"), "{seen}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_start_again_drops_the_count_before() {
        let args = args_again(2);
        assert_eq!(args.last().map(String::as_str), Some("--gpu-tried=2"));
        assert_eq!(args.iter().filter(|a| a.starts_with(TRIED_ARG)).count(), 1);
    }
}
