//! Scanner-Modul: backend, options, devices, scanimage, interleave, blank.

pub mod backend;
pub mod blank;
pub mod buttons;
#[cfg_attr(windows, allow(dead_code))]
pub mod devices;
pub mod escl;
pub mod interleave;
pub mod options;
pub mod scan;
#[cfg_attr(windows, allow(dead_code))]
pub mod scanimage;
#[cfg_attr(not(windows), allow(dead_code))]
pub mod wia;

use std::path::PathBuf;
use std::sync::mpsc::Sender;
use std::sync::Arc;

use backend::{CancelToken, Device, ScanEvent, ScanRequest, ScannerBackend};
use options::DeviceOptions;

/// The scanner system this platform scans through, as the app names it.
pub const SYSTEM: &str = if cfg!(windows) { "WIA" } else { "SANE" };

/// The backends for this platform: Windows Image Acquisition on Windows, SANE elsewhere, and
/// with `network` also scanners found on the network directly (eSCL), and those added by
/// their address.
pub fn platform_backend(network: bool, addresses: &[String]) -> Arc<dyn ScannerBackend> {
    #[cfg(windows)]
    let system: Arc<dyn ScannerBackend> = Arc::new(wia::WiaBackend);
    #[cfg(not(windows))]
    let system: Arc<dyn ScannerBackend> = Arc::new(scanimage::ScanimageBackend::new());
    if network || !addresses.is_empty() {
        let escl = escl::EsclBackend {
            search: network,
            addresses: addresses.to_vec(),
        };
        Arc::new(WithNetwork { system, escl })
    } else {
        system
    }
}

/// The system's scanners together with those the eSCL backend finds on the network.
struct WithNetwork {
    system: Arc<dyn ScannerBackend>,
    escl: escl::EsclBackend,
}

impl WithNetwork {
    fn backend_of(&self, device: &Device) -> &dyn ScannerBackend {
        if device.backend == escl::BACKEND {
            &self.escl
        } else {
            self.system.as_ref()
        }
    }
}

impl ScannerBackend for WithNetwork {
    /// Both searches at once. A search that fails doesn't hide what the other found; with
    /// nothing found at all, the system's error is the one to show.
    fn list_devices(&self) -> Result<Vec<Device>, crate::error::ScanError> {
        let (system, network) = std::thread::scope(|scope| {
            let network = scope.spawn(|| self.escl.list_devices());
            (self.system.list_devices(), network.join())
        });
        let network = network.ok().and_then(Result::ok).unwrap_or_default();
        match system {
            Ok(mut devices) => {
                devices.extend(network);
                Ok(devices)
            }
            Err(error) if network.is_empty() => Err(error),
            Err(_) => Ok(network),
        }
    }

    fn query_options(&self, device: &Device) -> Result<DeviceOptions, crate::error::ScanError> {
        self.backend_of(device).query_options(device)
    }

    fn scan(
        &self,
        request: &ScanRequest,
        cancel: CancelToken,
        events: Sender<ScanEvent>,
    ) -> Result<Vec<PathBuf>, crate::error::ScanError> {
        self.backend_of(&request.device)
            .scan(request, cancel, events)
    }
}
