//! Starting a scan with the button on the scanner. Some SANE drivers report the scanner's
//! buttons as options the user sets by pressing them (`scanimage -A` marks those
//! `[hardware]` or `[read-only]`); watching them means asking the scanner again and again.
//! Only scanners that report such buttons are asked, and only while nothing else uses them.

use std::sync::mpsc::{channel, Receiver};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::Duration;

use crate::scanner::backend::{CancelToken, Device, ScannerBackend};

/// How often the scanner is asked.
pub const INTERVAL: Duration = Duration::from_millis(1500);

/// Buttons that mean "scan" by their option name, as drivers call them (genesys: `scan`,
/// `file`, `email`, `copy`, `pdf`, `extra`; hp, avision, fujitsu: `…button…`).
fn is_scan_button(name: &str) -> bool {
    name.contains("button") || matches!(name, "scan" | "file" | "email" | "copy" | "pdf" | "extra")
}

/// The buttons in a scanner's `scanimage -A` output and whether each is pressed: boolean
/// options the user sets on the device, e.g. `--scan[=(yes|no)] [no] [hardware]`.
pub fn buttons(options: &str) -> Vec<(&str, bool)> {
    options
        .lines()
        .filter_map(|line| {
            let line = line.trim();
            if !(line.ends_with("[hardware]") || line.ends_with("[read-only]")) {
                return None;
            }
            let (name, rest) = line.strip_prefix("--")?.split_once("[=(yes|no)]")?;
            let pressed = match rest.split_whitespace().next()? {
                "[yes]" => true,
                "[no]" => false,
                _ => return None,
            };
            is_scan_button(name).then_some((name, pressed))
        })
        .collect()
}

/// A running watch: `pressed` gets a message each time a button goes down.
pub struct Watch {
    pub pressed: Receiver<()>,
    stop: CancelToken,
    thread: Option<JoinHandle<()>>,
}

impl Watch {
    /// Ends the watch and waits until it has let go of the scanner, so a scan can open it.
    pub fn stop(mut self) {
        self.stop.cancel();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

impl Drop for Watch {
    fn drop(&mut self) {
        self.stop.cancel();
    }
}

/// Asks `device` for its buttons every `interval` and reports each press: a button that is
/// down now and was up the time before. What is down when the watch starts is no press.
pub fn watch(backend: Arc<dyn ScannerBackend>, device: Device, interval: Duration) -> Watch {
    let (tx, pressed) = channel();
    let stop = CancelToken::new();
    let stopped = stop.clone();
    let thread = std::thread::spawn(move || {
        let mut down: Option<Vec<String>> = None;
        while !stopped.is_cancelled() {
            if let Ok(options) = backend.query_options(&device) {
                let now: Vec<String> = buttons(&options.raw)
                    .into_iter()
                    .filter(|(_, pressed)| *pressed)
                    .map(|(name, _)| name.to_string())
                    .collect();
                let newly = down
                    .as_ref()
                    .is_some_and(|before| now.iter().any(|name| !before.contains(name)));
                if newly && tx.send(()).is_err() {
                    return;
                }
                down = Some(now);
            }
            // In short naps, so stopping doesn't wait out the whole interval.
            let mut waited = Duration::ZERO;
            while waited < interval && !stopped.is_cancelled() {
                std::thread::sleep(Duration::from_millis(25));
                waited += Duration::from_millis(25);
            }
        }
    });
    Watch {
        pressed,
        stop,
        thread: Some(thread),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::ScanError;
    use crate::scanner::backend::{ScanEvent, ScanRequest};
    use crate::scanner::options::DeviceOptions;
    use std::path::PathBuf;
    use std::sync::Mutex;

    /// `scanimage -d test:0 --enable-test-options -A` of SANE's test device, which has
    /// options of every kind a driver can report.
    const TEST_DEVICE: &str = include_str!("../../tests/fixtures/test_device_options.txt");

    #[test]
    fn buttons_are_the_options_set_on_the_device() {
        // The test device's are no scan buttons by name: none.
        assert!(buttons(TEST_DEVICE).is_empty());
        let genesys = "  Buttons:\n    --scan[=(yes|no)] [no] [hardware]\n        Scan button\n    --file[=(yes|no)] [yes] [hardware]\n        File button\n    --page-loaded[=(yes|no)] [yes] [hardware]\n        Page loaded\n    --custom-gamma[=(yes|no)] [no]\n    --button-1[=(yes|no)] [no] [read-only]\n";
        assert_eq!(
            buttons(genesys),
            vec![("scan", false), ("file", true), ("button-1", false)]
        );
    }

    #[test]
    fn the_test_device_marks_hardware_options_as_this_expects() {
        // The format `buttons` reads, from real scanimage output.
        assert!(TEST_DEVICE.contains("--bool-hard-select-soft-detect[=(yes|no)] [no] [hardware]"));
        assert!(TEST_DEVICE.contains("--bool-soft-detect[=(yes|no)] [no] [read-only]"));
    }

    /// A scanner whose button state is scripted, one answer per question.
    struct Scripted(Mutex<Vec<bool>>);

    impl ScannerBackend for Scripted {
        fn list_devices(&self) -> Result<Vec<Device>, ScanError> {
            Ok(Vec::new())
        }
        fn query_options(&self, _: &Device) -> Result<DeviceOptions, ScanError> {
            let mut script = self.0.lock().unwrap();
            let down = if script.is_empty() {
                false
            } else {
                script.remove(0)
            };
            Ok(DeviceOptions {
                options: Vec::new(),
                raw: format!(
                    "    --scan[=(yes|no)] [{}] [hardware]\n",
                    if down { "yes" } else { "no" }
                ),
            })
        }
        fn scan(
            &self,
            _: &ScanRequest,
            _: CancelToken,
            _: std::sync::mpsc::Sender<ScanEvent>,
        ) -> Result<Vec<PathBuf>, ScanError> {
            unreachable!()
        }
    }

    fn device() -> Device {
        Device {
            name: "test".into(),
            backend: "test".into(),
            vendor: String::new(),
            model: String::new(),
            extra: String::new(),
        }
    }

    #[test]
    fn each_press_is_reported_once() {
        // Down at the start (no press), released, pressed and held, released, pressed.
        let script = vec![true, false, true, true, false, true, false];
        let asked = script.len();
        let backend = Arc::new(Scripted(Mutex::new(script)));
        let watch = watch(backend.clone(), device(), Duration::from_millis(1));
        while !backend.0.lock().unwrap().is_empty() {
            std::thread::sleep(Duration::from_millis(5));
        }
        std::thread::sleep(Duration::from_millis(60));
        let presses = watch.pressed.try_iter().count();
        watch.stop();
        assert_eq!(presses, 2, "of {asked} answers");
    }
}
