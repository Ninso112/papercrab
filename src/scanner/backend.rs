//! Scanner-Backend hinter einem Trait. MVP: `scanimage`-Subprozess.
//! Später libsane per FFI, ohne GUI anzufassen.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use crate::error::ScanError;
use crate::scanner::options::DeviceOptions;

/// Ein von SANE gefundenes Gerät.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Device {
    /// Voller Gerätename, z.B. `brother4:bus1;dev3`. Kann sich ändern!
    pub name: String,
    /// Backend-Präfix vor `:`, z.B. `brother4`, `epsonds`, `airscan`.
    pub backend: String,
    /// Hersteller (aus scanimage -L), z.B. `Brother`.
    pub vendor: String,
    /// Modell, z.B. `DCP-L2550DN`.
    pub model: String,
    /// Zusatzinfo.
    pub extra: String,
}

impl Device {
    /// Stabiler Schlüssel über Hersteller+Modell (nicht der volle Name!).
    pub fn match_key(&self) -> String {
        device_match_key(&self.vendor, &self.model)
    }

    pub fn label(&self) -> String {
        let vm = format!("{} {}", self.vendor, self.model).trim().to_string();
        if vm.is_empty() {
            self.name.clone()
        } else {
            format!("{vm} ({})", self.backend)
        }
    }
}

/// Stabiler Schlüssel aus Hersteller+Modell.
pub fn device_match_key(vendor: &str, model: &str) -> String {
    format!("{}|{}", norm_key(vendor), norm_key(model))
}

fn norm_key(s: &str) -> String {
    s.to_lowercase()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .trim()
        .to_string()
}

/// Wählt ein Gerät aus. `name` = voller scanimage-Name; `match_key` für Wiedererkennung.
#[derive(Clone, Debug, Default)]
pub struct DeviceSelector {
    pub name: Option<String>,
    pub match_key: Option<String>,
    pub backend: Option<String>,
}

/// Findet ein Gerät zu einem Selector. Bevorzugt match_key (Hersteller+Modell), dann Name.
pub fn match_device<'a>(devices: &'a [Device], sel: &DeviceSelector) -> Option<&'a Device> {
    if let Some(key) = &sel.match_key {
        if let Some(d) = devices.iter().find(|d| d.match_key() == *key) {
            return Some(d);
        }
        // match_key + backend
        if let Some(b) = &sel.backend {
            if let Some(d) = devices
                .iter()
                .find(|d| d.match_key() == *key && d.backend.eq_ignore_ascii_case(b))
            {
                return Some(d);
            }
        }
        // nur Hersteller+Modell-Teil
        if let Some(d) = devices.iter().find(|d| d.match_key() == *key) {
            return Some(d);
        }
    }
    if let Some(name) = &sel.name {
        if let Some(d) = devices.iter().find(|d| d.name == *name) {
            return Some(d);
        }
    }
    None
}

/// Abbruch-Token für laufende Scans.
#[derive(Clone, Default)]
pub struct CancelToken(Arc<AtomicBool>);

impl CancelToken {
    pub fn new() -> Self {
        Self(Arc::new(AtomicBool::new(false)))
    }
    pub fn cancel(&self) {
        self.0.store(true, Ordering::SeqCst);
    }
    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::SeqCst)
    }
}

/// Ein manueller Override einer scanimage-Option.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct OptionOverride {
    /// Optionsname ohne `--`.
    pub name: String,
    /// Wert als String (für bool "yes"/"no" etc.).
    pub value: String,
}

/// Scan-Auftrag.
#[derive(Clone, Debug)]
pub struct ScanRequest {
    pub device: Device,
    /// Konkreter Quellen-Wert (z.B. "ADF Front"); `None` = Gerätedefault.
    pub source_value: Option<String>,
    /// Name der Quellen-Option (üblich "source").
    pub source_option_name: Option<String>,
    /// Konkreter Farbmodus-Wert.
    pub mode_value: Option<String>,
    pub mode_option_name: Option<String>,
    /// Auflösung in dpi.
    pub resolution: Option<u32>,
    pub resolution_option_name: Option<String>,
    /// Weitere Overrides aus dem Erweitert-Bereich.
    pub extra: Vec<OptionOverride>,
    /// Temp-Ausgabeverzeichnis.
    pub output_dir: PathBuf,
    /// ADF-Stapel (`--batch`) vs. einzelne Seite.
    pub batch: bool,
}

/// Fortschritts-Events.
#[derive(Clone, Debug)]
pub enum ScanEvent {
    /// Menschlicher Fortschrittstext.
    Progress(String),
    /// Eine Seite wurde fertig gelesen.
    Page { index: usize },
}

/// Scanner-Backend.
pub trait ScannerBackend: Send + Sync {
    fn list_devices(&self) -> Result<Vec<Device>, ScanError>;
    fn query_options(&self, device: &Device) -> Result<DeviceOptions, ScanError>;
    /// Scannt; sendet Events auf `events`; liefert Seiten (Bilddateien).
    fn scan(
        &self,
        request: &ScanRequest,
        cancel: CancelToken,
        events: std::sync::mpsc::Sender<ScanEvent>,
    ) -> Result<Vec<PathBuf>, ScanError>;
}

/// Option names and values the built-in backends (WIA, eSCL) report, worded like
/// scanimage's so the same heuristics classify them.
pub mod names {
    pub const SOURCE: &str = "source";
    pub const MODE: &str = "mode";
    pub const RESOLUTION: &str = "resolution";

    pub const SOURCE_FLATBED: &str = "Flatbed";
    pub const SOURCE_FEEDER: &str = "Feeder";
    pub const SOURCE_DUPLEX: &str = "Feeder Duplex";
    pub const MODE_COLOR: &str = "Color";
    pub const MODE_GRAY: &str = "Gray";
    pub const MODE_BW: &str = "Black & White";
}
