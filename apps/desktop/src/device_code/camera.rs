//! The form owns the camera. Cancelling, navigating or closing the window
//! drops it immediately, even during a permission prompt or between polls.
use super::{DIGITS, DeviceCode, Method};
use crate::desktop::{Desktop, Screen};
use gpui::{App, Context, Focusable, Task, Window};
use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Error {
    Unavailable,
    Invalid,
    Timeout,
}

impl Error {
    fn message(self) -> &'static str {
        match self {
            Self::Unavailable if cfg!(target_os = "macos") => {
                "Open the Mac app and allow camera access, or enter the code."
            }
            Self::Unavailable => "Check camera access and zbarcam, or enter the code.",
            Self::Invalid => "Invalid QR. Scan the owner’s full device code.",
            Self::Timeout => "No QR found. Try again or enter the code.",
        }
    }
}

fn parse(bytes: Vec<u8>) -> Result<String, Error> {
    if bytes.len() != DIGITS || !bytes.iter().all(u8::is_ascii_hexdigit) {
        return Err(Error::Invalid);
    }
    String::from_utf8(bytes).map_err(|_| Error::Invalid)
}

type Capture = Result<Vec<u8>, Error>;

#[cfg(test)]
pub(crate) struct TestCamera(pub async_channel::Receiver<Capture>);
#[cfg(test)]
impl gpui::Global for TestCamera {}

pub(super) struct Scan {
    camera: Camera,
    _poll: Task<()>,
}

enum Camera {
    Local(platform::Camera),
    #[cfg(test)]
    Simulated(async_channel::Receiver<Capture>),
}

impl Camera {
    fn open(_cx: &App) -> Result<Self, Error> {
        #[cfg(test)]
        if _cx.is_test() {
            return _cx
                .try_global::<TestCamera>()
                .map(|c| Self::Simulated(c.0.clone()))
                .ok_or(Error::Unavailable);
        }
        platform::Camera::open().map(Self::Local)
    }

    fn poll(&mut self) -> Option<Capture> {
        match self {
            Self::Local(camera) => camera.poll(),
            #[cfg(test)]
            Self::Simulated(camera) => camera.try_recv().ok(),
        }
    }
}

pub(super) fn start(v: &mut Desktop, w: &mut Window, cx: &mut Context<Desktop>) {
    let Some(id) = v.selected_person.clone() else {
        return;
    };
    let active = v.active.clone();
    // Discard any previous match before trying to open a camera.
    let mut entry = DeviceCode::new(&id, w, cx);
    entry.reveal_feedback = true;
    v.public_details = false;
    match Camera::open(cx) {
        Err(error) => entry.input_error = Some(error.message()),
        Ok(camera) => {
            w.focus(&v.focus, cx);
            let deadline = cx.background_executor().now() + Duration::from_secs(30);
            let poll = cx.spawn_in(w, async move |view, cx| {
                loop {
                    cx.background_executor()
                        .timer(Duration::from_millis(100))
                        .await;
                    let expired = cx.background_executor().now() >= deadline;
                    let pending = view.update_in(cx, |v, w, cx| {
                        if v.screen != Screen::Verify
                            || v.active != active
                            || v.selected_person.as_ref() != Some(&id)
                        {
                            v.device_code = None;
                            cx.notify();
                            return false;
                        }
                        let Some(entry) = &mut v.device_code else {
                            return false;
                        };
                        entry.poll_camera(expired, w, cx)
                    });
                    if !matches!(pending, Ok(true)) {
                        break;
                    }
                }
            });
            entry.method = Method::Scanning(Scan {
                camera,
                _poll: poll,
            });
        }
    }
    v.device_code = Some(entry);
    cx.notify();
}

impl DeviceCode {
    fn poll_camera(&mut self, expired: bool, w: &mut Window, cx: &mut Context<Desktop>) -> bool {
        let Method::Scanning(scan) = &mut self.method else {
            return false;
        };
        let result = if expired {
            Err(Error::Timeout)
        } else if let Some(result) = scan.camera.poll() {
            result.and_then(parse)
        } else {
            return true;
        };
        self.method = Method::Entry;
        self.reveal_feedback = true;
        match result {
            Ok(code) => self.fill(None, &code, w, cx),
            Err(error) => {
                self.input_error = Some(error.message());
                self.inputs[0].read(cx).focus_handle(cx).focus(w, cx);
            }
        }
        cx.notify();
        false
    }
}

#[cfg(target_os = "macos")]
mod platform {
    use super::{Capture, DIGITS, Error};
    use std::{ffi::c_void, ptr::NonNull};

    unsafe extern "C" {
        fn moose_camera_open() -> *mut c_void;
        fn moose_camera_poll(camera: *mut c_void, output: *mut u8) -> i32;
        fn moose_camera_close(camera: *mut c_void);
    }

    pub(super) struct Camera(NonNull<c_void>);

    impl Camera {
        pub(super) fn open() -> Result<Self, Error> {
            // SAFETY: The bridge takes no arguments and returns a retained object or null.
            NonNull::new(unsafe { moose_camera_open() })
                .map(Self)
                .ok_or(Error::Unavailable)
        }
        pub(super) fn poll(&mut self) -> Option<Capture> {
            let mut bytes = [0; DIGITS];
            // SAFETY: The retained camera is live and the bridge synchronously
            // writes exactly 64 bytes on success. It never keeps this pointer.
            match unsafe { moose_camera_poll(self.0.as_ptr(), bytes.as_mut_ptr()) } {
                0 => None,
                1 => Some(Ok(bytes.to_vec())),
                2 => Some(Err(Error::Invalid)),
                _ => Some(Err(Error::Unavailable)),
            }
        }
    }

    impl Drop for Camera {
        fn drop(&mut self) {
            // SAFETY: This is the unique owner of the retained object from open.
            unsafe { moose_camera_close(self.0.as_ptr()) };
        }
    }
}

// Use an optional system scanner at a fixed path. Never search the current
// directory or PATH, pass it contact data, or forward camera output to a log.
#[cfg(any(not(target_os = "macos"), test))]
mod zbar {
    use super::{Capture, DIGITS, Error};
    use std::io::Read;
    use std::process::{Child, Command, Stdio};

    pub(super) struct Camera(Child);

    impl Camera {
        #[cfg(not(target_os = "macos"))]
        pub(super) fn open() -> Result<Self, Error> {
            #[cfg(windows)]
            let mut command = {
                use std::os::windows::process::CommandExt;
                let mut cmd = Command::new(r"C:\Program Files\ZBar\bin\zbarcam.exe");
                cmd.current_dir(r"C:\Program Files\ZBar\bin")
                    .creation_flags(0x08000000);
                cmd
            };
            #[cfg(not(windows))]
            let mut command = Command::new("/usr/bin/zbarcam");
            Self::spawn(command.args([
                "--nodbus",
                "--nodisplay",
                "--quiet",
                "--oneshot",
                "--raw",
                "--set",
                "disable",
                "--set",
                "qrcode.enable",
            ]))
        }

        fn spawn(command: &mut Command) -> Result<Self, Error> {
            command
                .stdin(Stdio::null())
                .stderr(Stdio::null())
                .stdout(Stdio::piped())
                .spawn()
                .map(Self)
                .map_err(|_| Error::Unavailable)
        }

        pub(super) fn poll(&mut self) -> Option<Capture> {
            match self.0.try_wait() {
                Ok(None) => return None,
                Ok(Some(status)) if status.success() => {}
                _ => return Some(Err(Error::Unavailable)),
            }
            // One raw symbol has no delimiter. Keep one extra byte to reject
            // any trailing data, including newlines and embedded NULs.
            let mut bytes = Vec::new();
            let stdout = self.0.stdout.take()?;
            Some(
                stdout
                    .take((DIGITS + 1) as u64)
                    .read_to_end(&mut bytes)
                    .map(|_| bytes)
                    .map_err(|_| Error::Unavailable),
            )
        }
    }

    impl Drop for Camera {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }

    #[cfg(all(test, unix))]
    #[test]
    fn one_shot_camera_limits_output_and_reports_failure() {
        for (command, length) in [
            ("printf '%064d' 0", Some(64)),
            ("printf '%0100d' 0", Some(65)),
            ("exit 1", None),
        ] {
            let mut camera = Camera::spawn(Command::new("/bin/sh").args(["-c", command])).unwrap();
            camera.0.wait().unwrap();
            assert_eq!(camera.poll().unwrap().ok().map(|b| b.len()), length);
        }
        let mut camera = Camera::spawn(Command::new("/bin/sleep").arg("20")).unwrap();
        assert_eq!(camera.poll(), None);
        drop(camera);
    }
}

#[cfg(not(target_os = "macos"))]
use zbar as platform;
