//! Scanner-Modul: backend, options, devices, scanimage, interleave, blank.

pub mod backend;
pub mod blank;
#[cfg_attr(windows, allow(dead_code))]
pub mod devices;
pub mod interleave;
pub mod options;
pub mod scan;
#[cfg_attr(windows, allow(dead_code))]
pub mod scanimage;
#[cfg_attr(not(windows), allow(dead_code))]
pub mod wia;

use std::sync::Arc;

/// The scanner system this platform scans through, as the app names it.
pub const SYSTEM: &str = if cfg!(windows) { "WIA" } else { "SANE" };

/// The backend for this platform: Windows Image Acquisition on Windows, SANE elsewhere.
pub fn platform_backend() -> Arc<dyn backend::ScannerBackend> {
    #[cfg(windows)]
    return Arc::new(wia::WiaBackend);
    #[cfg(not(windows))]
    return Arc::new(scanimage::ScanimageBackend::new());
}
