//! The app's log, kept in a file beside the projects as well as on the console (which a release
//! build on Windows hasn't got): `tooncraft.log` for this run, `tooncraft.previous.log` for the
//! one before, so what happened before a crash is still there when the app is started again. A
//! panic is written to it before the app goes.

use std::fs::File;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// This run's log file (the run before's kept beside it), started afresh. None if it can't be
/// made (the log then goes to the console only).
pub fn open(path: &Path) -> Option<File> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).ok()?;
    }
    if path.exists() {
        let _ = std::fs::rename(path, previous(path));
    }
    File::create(path).ok()
}

/// Where the run before's log is kept.
pub fn previous(path: &Path) -> PathBuf {
    path.with_extension("previous.log")
}

/// The console and the file, each line to both.
struct Both(Option<Mutex<File>>);

impl Write for Both {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        let _ = std::io::stderr().write_all(buf);
        if let Some(Ok(mut f)) = self.0.as_ref().map(Mutex::lock) {
            let _ = f.write_all(buf);
        }
        Ok(buf.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        let _ = std::io::stderr().flush();
        if let Some(Ok(mut f)) = self.0.as_ref().map(Mutex::lock) {
            let _ = f.flush();
        }
        Ok(())
    }
}

/// Starts the log (Info and up unless `RUST_LOG` says otherwise) to the console and `path`, and
/// writes any panic to it.
pub fn start(path: &Path) {
    let file = open(path);
    let made = file.is_some();
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info"))
        .target(env_logger::Target::Pipe(Box::new(Both(file.map(Mutex::new)))))
        .init();
    if !made {
        log::warn!("the log file {} couldn't be made", path.display());
    }
    let before = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        log::error!("panic: {info}");
        log::logger().flush();
        before(info);
    }));
}

#[cfg(test)]
mod tests {
    #[test]
    fn each_run_has_its_own_log_and_keeps_the_one_before() {
        let dir = std::env::temp_dir().join(format!("tooncraft-log-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join("ToonCraft").join("tooncraft.log");
        let mut first = super::open(&path).unwrap();
        std::io::Write::write_all(&mut first, b"run one\n").unwrap();
        drop(first);
        let second = super::open(&path).unwrap();
        drop(second);
        assert_eq!(std::fs::read_to_string(super::previous(&path)).unwrap(), "run one\n");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "");
        assert!(super::previous(&path).ends_with("tooncraft.previous.log"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
