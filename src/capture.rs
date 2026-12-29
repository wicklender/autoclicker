//! Non-blocking key capture. The caller polls, so a GUI never freezes.

use std::{
    os::fd::AsRawFd,
    path::PathBuf,
    time::{Duration, Instant},
};

use input_linux::{Key, sys::input_event};

use crate::InputDevice;

const EV_KEY: u16 = input_linux::sys::EV_KEY as u16;

/// Left Ctrl and C cannot be captured, so that Ctrl+C keeps working.
fn is_blacklisted(code: u16) -> bool {
    [input_linux::sys::KEY_LEFTCTRL, input_linux::sys::KEY_C].contains(&i32::from(code))
}

/// A readable name for a key code.
pub fn key_label(code: u16) -> String {
    match Key::from_code(code) {
        Ok(key) => format!("{key:?} ({code})"),
        Err(_) => format!("code {code}"),
    }
}

#[derive(Debug)]
pub enum CaptureStatus {
    Waiting,
    Captured(u16),
    Rejected(u16),
    TimedOut,
    Failed(String),
}

/// One capture in progress. Dropping it releases the device, which is how it
/// is cancelled.
pub struct Capture {
    device: InputDevice,
    deadline: Instant,
    grabbed: bool,
    pressed: Option<u16>,
}

impl Capture {
    pub fn start(path: PathBuf, timeout: Duration) -> Result<Self, String> {
        Ok(Self {
            device: InputDevice::dev_open(path)?,
            deadline: Instant::now() + timeout,
            grabbed: false,
            pressed: None,
        })
    }

    pub fn remaining(&self) -> Duration {
        self.deadline.saturating_duration_since(Instant::now())
    }

    /// Never blocks. Call repeatedly until it returns something but `Waiting`,
    /// then drop the capture.
    pub fn poll(&mut self) -> CaptureStatus {
        if self.remaining().is_zero() {
            return match self.pressed {
                Some(code) => finished(code),
                None => CaptureStatus::TimedOut,
            };
        }

        if !self.grabbed {
            // Do not grab while e.g. Space, used to click "Capture", is held.
            if self.device.any_key_down() {
                return CaptureStatus::Waiting;
            }
            if let Err(err) = self.device.grab(true) {
                return CaptureStatus::Failed(format!(
                    "cannot grab the device (is another program using it?): {err}"
                ));
            }
            self.grabbed = true;
            self.device.empty_read_buffer();
            return CaptureStatus::Waiting;
        }

        let mut events: [input_event; 1] = unsafe { std::mem::zeroed() };
        while self.has_data() {
            let len = match self.device.read(&mut events) {
                Ok(len) => len,
                Err(err) => return CaptureStatus::Failed(err.to_string()),
            };
            for event in &events[..len] {
                if event.type_ != EV_KEY {
                    continue;
                }
                match (self.pressed, event.value) {
                    (None, 1) => self.pressed = Some(event.code),
                    // Finish on release, so the key is not held when ungrabbed.
                    (Some(code), 0) if code == event.code => return finished(code),
                    _ => {}
                }
            }
        }
        CaptureStatus::Waiting
    }

    fn has_data(&self) -> bool {
        let mut pollfd = nix::libc::pollfd {
            fd: self.device.handler.as_inner().as_raw_fd(),
            events: nix::libc::POLLIN,
            revents: 0,
        };
        // SAFETY: one valid pollfd and a zero timeout.
        unsafe { nix::libc::poll(&mut pollfd, 1, 0) > 0 }
    }
}

impl Drop for Capture {
    fn drop(&mut self) {
        if self.grabbed {
            // Closing the file would release it too; this makes it explicit.
            let _ = self.device.grab(false);
        }
    }
}

fn finished(code: u16) -> CaptureStatus {
    if is_blacklisted(code) {
        CaptureStatus::Rejected(code)
    } else {
        CaptureStatus::Captured(code)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn left_ctrl_and_c_are_rejected() {
        assert!(matches!(finished(29), CaptureStatus::Rejected(29)));
        assert!(matches!(finished(46), CaptureStatus::Rejected(46)));
        assert!(matches!(finished(275), CaptureStatus::Captured(275)));
    }

    #[test]
    fn labels_include_the_code() {
        assert!(key_label(275).ends_with("(275)"));
    }
}
