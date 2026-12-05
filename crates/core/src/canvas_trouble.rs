//! A canvas no GPU device can be made for (Android): the render thread makes one the way it
//! prefers, then the other way (the GPU's usual way or OpenGL ES: see [`make_either`]); a device
//! made that can't draw ([`never_draws`]: an old driver, a surface it can't set up) counts as none,
//! and the other way is tried next. When neither works a few tries in a row, the user is told once
//! ([`CanvasWatch`]) in place of a canvas left black, while the thread goes on trying.

/// What the user is told when no GPU device can be made to draw the canvas.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct CanvasTrouble {
    pub title: String,
    pub message: String,
}

/// Tries in a row that made no device either way before the user is told (a window's surface can
/// be refused for a moment as it comes).
pub(crate) const TOLD_AFTER: u32 = 2;

/// A device from `make` (`true`: with OpenGL ES alone), made with OpenGL ES first when `gl_first`,
/// else the usual way first, and the other way when that fails; with whether it is OpenGL ES's.
/// When neither is made, both reasons.
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
pub(crate) fn make_either<T>(
    gl_first: bool,
    mut make: impl FnMut(bool) -> Result<T, String>,
) -> Result<(T, bool), String> {
    let first = match make(gl_first) {
        Ok(d) => return Ok((d, gl_first)),
        Err(e) => e,
    };
    let way = |gl: bool| if gl { "with OpenGL ES" } else { "the usual way" };
    match make(!gl_first) {
        Ok(d) => {
            log::warn!("no GPU device {} ({first}): the canvas drawn {}", way(gl_first), way(!gl_first));
            Ok((d, !gl_first))
        }
        Err(second) => Err(format!("{first}; {}: {second}", way(!gl_first))),
    }
}

/// Tries at a device's first frame that the window's surface refused (not set up, or no image
/// given) after which the device counts as one that can't draw (a second or two).
pub(crate) const FIRST_FRAME_TRIES: u32 = 100;

/// Whether a device that hasn't `drew` a frame yet can't draw: its surface refused
/// [`FIRST_FRAME_TRIES`] tries at its first frame, or making that frame gave `errors` (a driver
/// that can't run what it is given draws nothing, error after error).
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
pub(crate) fn never_draws(drew: bool, refused: u32, errors: u64) -> bool {
    !drew && (refused >= FIRST_FRAME_TRIES || errors > 0)
}

/// Whether a device can be made for the canvas, and whether its failing has been told.
#[derive(Clone, Debug, Default)]
pub(crate) struct CanvasWatch {
    /// The tries in a row that made none, while they fail.
    failed: u32,
    told: bool,
}

impl CanvasWatch {
    /// A try made no device either way.
    #[cfg_attr(not(target_os = "android"), allow(dead_code))]
    pub(crate) fn failed(&mut self) {
        self.failed = self.failed.saturating_add(1);
    }

    /// A device was made: a failure after is told again.
    #[cfg_attr(not(target_os = "android"), allow(dead_code))]
    pub(crate) fn made(&mut self) {
        self.failed = 0;
        self.told = false;
    }

    /// What to tell, once [`TOLD_AFTER`] tries in a row made none, and not again until a device
    /// was made.
    pub(crate) fn take(&mut self) -> Option<CanvasTrouble> {
        if self.told || self.failed < TOLD_AFTER {
            return None;
        }
        self.told = true;
        Some(CanvasTrouble {
            title: "The Canvas Can't Be Shown".to_owned(),
            message: "This device's graphics couldn't be started to draw it, with Vulkan or with OpenGL ES. Your \
                      project is safe and saves as usual, and the canvas keeps trying to come on.\n\nClosing other \
                      apps or restarting the device may help. If it doesn't, share the log from Help."
                .to_owned(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The usual way first; OpenGL ES when it fails; told nothing until both fail
    /// [`TOLD_AFTER`] tries in a row, then once until a device is made again.
    #[test]
    fn a_canvas_with_no_device_either_way_is_told_once_after_a_few_tries() {
        let mut tried = Vec::new();
        let made = make_either(false, |gl| {
            tried.push(gl);
            if gl { Ok("gles") } else { Err("no Vulkan".to_owned()) }
        });
        assert_eq!(made, Ok(("gles", true)));
        assert_eq!(tried, [false, true]);

        // OpenGL ES first (devices lost before their first frame), the usual way after
        tried.clear();
        let made = make_either(true, |gl| {
            tried.push(gl);
            if gl { Err("no EGL".to_owned()) } else { Ok("vulkan") }
        });
        assert_eq!(made, Ok(("vulkan", false)));
        assert_eq!(tried, [true, false]);

        // a device the preferred way: the other never tried
        tried.clear();
        assert_eq!(
            make_either(false, |gl| {
                tried.push(gl);
                Ok::<_, String>(1)
            }),
            Ok((1, false))
        );
        assert_eq!(tried, [false]);

        let neither =
            make_either(false, |gl| Err::<(), _>(if gl { "no EGL".to_owned() } else { "no Vulkan".to_owned() }));
        assert_eq!(neither, Err("no Vulkan; with OpenGL ES: no EGL".to_owned()));

        let mut w = CanvasWatch::default();
        assert_eq!(w.take(), None);
        w.failed();
        assert_eq!(w.take(), None, "a first failure can be the surface refused for a moment");
        w.failed();
        let told = w.take().expect("told after two tries");
        assert_eq!(told.title, "The Canvas Can't Be Shown");
        assert!(told.message.contains("OpenGL ES") && told.message.contains("Your project is safe"));
        w.failed();
        assert_eq!(w.take(), None, "told once while it fails");
        // a device made, then lost and none made again: told again
        w.made();
        assert_eq!(w.take(), None);
        w.failed();
        w.failed();
        assert!(w.take().is_some());
    }

    /// A device made whose surface never gives an image, or whose first frame errs, can't draw;
    /// once it drew, neither counts (a lost device is made again its own way).
    #[test]
    fn a_device_whose_first_frame_never_comes_or_errs_never_draws() {
        assert!(!never_draws(false, 0, 0));
        assert!(!never_draws(false, FIRST_FRAME_TRIES - 1, 0), "a surface refused a while as the window comes");
        assert!(never_draws(false, FIRST_FRAME_TRIES, 0));
        assert!(never_draws(false, 0, 1));
        assert!(!never_draws(true, FIRST_FRAME_TRIES, 3));
    }
}
