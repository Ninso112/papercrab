//! Konfiguration als TOML in ~/.config/<appname>/config.toml.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::error::ConfigError;
use crate::scanner::backend::{device_match_key, OptionOverride};

pub const APP_NAME: &str = "papercrab";
pub const DEFAULT_FILENAME_SCHEMA: &str = "scan_%Y-%m-%d_%H%M%S.pdf";
pub const DEFAULT_OCR_LANGUAGE: &str = "deu";
/// How many saved PDFs the recent list keeps.
pub const RECENT_FILES: usize = 5;

/// Ein gespeichertes Geräteprofil.
/// Gerät wird über Hersteller+Modell wiedererkannt, NICHT über den vollen Gerätenamen.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct DeviceProfile {
    /// Anzeigename, z.B. "Brother – Einzug – 300 dpi Graustufen".
    pub name: String,
    pub device_vendor: String,
    pub device_model: String,
    pub device_backend: String,
    /// Hersteller+Modell-Schlüssel.
    pub match_key: String,
    /// Quellen-Wert, z.B. "ADF Front". `None` = Gerätedefault.
    #[serde(default)]
    pub source_value: Option<String>,
    #[serde(default)]
    pub source_option_name: Option<String>,
    /// Quellen-Typ-Label ("Flachbett"/"Einzug einseitig"/"Einzug duplex").
    #[serde(default)]
    pub source_kind: String,
    /// Farbmodus-Wert, z.B. "Gray".
    #[serde(default)]
    pub mode_value: Option<String>,
    #[serde(default)]
    pub mode_option_name: Option<String>,
    #[serde(default)]
    pub color_mode: String,
    #[serde(default)]
    pub resolution: Option<u32>,
    #[serde(default)]
    pub resolution_option_name: Option<String>,
    /// Overrides aus "Erweitert".
    #[serde(default)]
    pub extra: Vec<OptionOverride>,
}

/// Gesamtkonfiguration.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Config {
    /// Name des Standardprofils.
    #[serde(default)]
    pub default_profile: Option<String>,
    /// Zielordner für PDFs.
    #[serde(default)]
    pub target_dir: Option<PathBuf>,
    /// Paperless-ngx-Consume-Ordner.
    #[serde(default)]
    pub paperless_consume_dir: Option<PathBuf>,
    /// OCR an/aus (ocrmypdf).
    #[serde(default)]
    pub ocr_enabled: bool,
    /// OCR-Sprache, Default deu.
    #[serde(default = "default_ocr_language")]
    pub ocr_language: String,
    /// Dateinamensschema, z.B. scan_%Y-%m-%d_%H%M%S.pdf.
    #[serde(default = "default_filename_schema")]
    pub filename_schema: String,
    /// Leerseiten automatisch entfernen.
    #[serde(default)]
    pub remove_blank_pages: bool,
    /// The author written into every PDF's properties.
    #[serde(default)]
    pub pdf_author: String,
    /// How strongly color and grayscale pages are compressed in the PDF.
    #[serde(default)]
    pub pdf_quality: crate::pdf::Quality,
    /// Write the archival format PDF/A.
    #[serde(default)]
    pub pdfa: bool,
    /// With OCR: turn pages scanned upside down the right way up.
    #[serde(default)]
    pub rotate_pages: bool,
    /// With OCR: name PDFs that go to Paperless or the target folder after their date and
    /// first line.
    #[serde(default)]
    pub name_from_content: bool,
    /// Look for network scanners directly (eSCL/AirScan), without a driver. Off by default on
    /// Linux, where SANE's airscan backend finds the same scanners.
    #[serde(default = "default_network_scanners")]
    pub network_scanners: bool,
    /// Desktop notifications when a scan or PDF is done in the background.
    #[serde(default = "default_true")]
    pub notifications: bool,
    /// Where the archive is backed up to.
    #[serde(default)]
    pub backup_dir: Option<PathBuf>,
    /// Back the archive up after each saved PDF.
    #[serde(default)]
    pub backup_after_save: bool,
    /// When the last backup was, seconds since 1970.
    #[serde(default)]
    pub last_backup: Option<i64>,
    /// The printer for Print and Copy; none: the system's default.
    #[serde(default)]
    pub printer: Option<String>,
    /// Start a scan when a button on the scanner is pressed (scanners that report theirs).
    #[serde(default)]
    pub scan_button: bool,
    /// Network scanners added by hand, as eSCL addresses.
    #[serde(default)]
    pub network_addresses: Vec<String>,
    /// Start a new PDF at each blank separator sheet.
    #[serde(default)]
    pub split_at_blank: bool,
    /// Straighten tilted pages after scanning.
    #[serde(default)]
    pub straighten: bool,
    /// Cut off the dark border beside the sheet after scanning.
    #[serde(default)]
    pub trim_borders: bool,
    /// The PDFs saved last, newest first.
    #[serde(default)]
    pub recent_files: Vec<PathBuf>,
    /// A page with less ink than this, in percent of its area, counts as blank.
    #[serde(default = "default_blank_threshold")]
    pub blank_threshold_percent: f32,
    /// UI language: "en" (default), "de", "fr", "es" or "it".
    #[serde(default = "default_language")]
    pub language: String,
    /// Update channel: "stable" (default) or "nightly".
    #[serde(default)]
    pub update_channel: crate::update::Channel,
    /// Look for an update when the app starts.
    #[serde(default = "default_true")]
    pub check_updates: bool,
    /// Gespeicherte Geräteprofile.
    #[serde(default)]
    pub profiles: Vec<DeviceProfile>,
}

fn default_blank_threshold() -> f32 {
    crate::scanner::blank::DEFAULT_THRESHOLD_PERCENT
}

fn default_network_scanners() -> bool {
    !cfg!(target_os = "linux")
}

fn default_true() -> bool {
    true
}

fn default_language() -> String {
    "en".to_string()
}

fn default_ocr_language() -> String {
    DEFAULT_OCR_LANGUAGE.to_string()
}
fn default_filename_schema() -> String {
    DEFAULT_FILENAME_SCHEMA.to_string()
}

impl Default for Config {
    fn default() -> Self {
        Self {
            default_profile: None,
            target_dir: None,
            paperless_consume_dir: None,
            ocr_enabled: false,
            ocr_language: default_ocr_language(),
            filename_schema: default_filename_schema(),
            remove_blank_pages: false,
            pdf_author: String::new(),
            pdf_quality: Default::default(),
            pdfa: false,
            rotate_pages: false,
            name_from_content: false,
            network_scanners: default_network_scanners(),
            backup_dir: None,
            backup_after_save: false,
            last_backup: None,
            notifications: true,
            printer: None,
            scan_button: false,
            network_addresses: Vec::new(),
            split_at_blank: false,
            straighten: false,
            trim_borders: false,
            recent_files: Vec::new(),
            blank_threshold_percent: default_blank_threshold(),
            language: default_language(),
            update_channel: Default::default(),
            check_updates: true,
            profiles: Vec::new(),
        }
    }
}

/// ~/.config/papercrab
pub fn config_dir() -> Option<PathBuf> {
    directories::BaseDirs::new().map(|b| b.config_dir().join(APP_NAME))
}

/// ~/.config/papercrab/config.toml
pub fn config_path() -> Option<PathBuf> {
    config_dir().map(|d| d.join("config.toml"))
}

impl Config {
    /// Lädt Config; fehlende Datei -> Default.
    pub fn load() -> Result<Self, ConfigError> {
        let Some(path) = config_path() else {
            return Ok(Self::default());
        };
        Self::load_from(&path)
    }

    pub fn load_from(path: &Path) -> Result<Self, ConfigError> {
        if !path.exists() {
            return Ok(Self::default());
        }
        let text = std::fs::read_to_string(path).map_err(|e| ConfigError::Read(e.to_string()))?;
        toml::from_str(&text).map_err(|e| ConfigError::Parse(e.to_string()))
    }

    /// Speichert; legt Verzeichnis an.
    pub fn save(&self) -> Result<(), ConfigError> {
        let Some(path) = config_path() else {
            return Err(ConfigError::Write(
                crate::i18n::t("no config directory").into(),
            ));
        };
        self.save_to(&path)
    }

    pub fn save_to(&self, path: &Path) -> Result<(), ConfigError> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| ConfigError::Write(e.to_string()))?;
        }
        let text = toml::to_string_pretty(self).map_err(|e| ConfigError::Parse(e.to_string()))?;
        std::fs::write(path, text).map_err(|e| ConfigError::Write(e.to_string()))
    }

    /// Puts `files` at the front of the recent list (each once, the newest few kept).
    pub fn remember_files(&mut self, files: &[PathBuf]) {
        for file in files {
            self.recent_files.retain(|f| f != file);
            self.recent_files.insert(0, file.clone());
        }
        self.recent_files.truncate(RECENT_FILES);
    }

    /// Findet ein Profil zu Hersteller+Modell.
    pub fn profile_for_device(&self, vendor: &str, model: &str) -> Option<&DeviceProfile> {
        let key = device_match_key(vendor, model);
        self.profiles.iter().find(|p| p.match_key == key)
    }

    /// Speichert/überschreibt ein Profil (nach match_key + name).
    pub fn upsert_profile(&mut self, profile: DeviceProfile) {
        if let Some(existing) = self
            .profiles
            .iter_mut()
            .find(|p| p.name == profile.name && p.match_key == profile.match_key)
        {
            *existing = profile;
        } else {
            self.profiles.push(profile);
        }
    }

    /// Standardprofil.
    pub fn default_profile(&self) -> Option<&DeviceProfile> {
        self.default_profile
            .as_ref()
            .and_then(|name| self.profiles.iter().find(|p| p.name == *name))
    }

    /// Dateiname aus Schema (chrono-Format + .pdf).
    pub fn filename_for_now(&self) -> String {
        let now = chrono::Local::now();
        let rendered = now.format(&self.filename_schema).to_string();
        let file_name = Path::new(&rendered)
            .file_name()
            .and_then(|name| name.to_str())
            .filter(|name| !name.is_empty())
            .unwrap_or("scan.pdf");
        if file_name.to_lowercase().ends_with(".pdf") {
            file_name.to_string()
        } else {
            format!("{file_name}.pdf")
        }
    }
}

// OptionOverride braucht Serialize/Deserialize für TOML.
// (in scanner::backend ergänzt)

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_toml() {
        let mut cfg = Config {
            ocr_language: "eng".into(),
            ocr_enabled: true,
            target_dir: Some(PathBuf::from("/tmp/scans")),
            ..Config::default()
        };
        cfg.upsert_profile(DeviceProfile {
            name: "Brother – Einzug – 300 dpi Graustufen".into(),
            device_vendor: "Brother".into(),
            device_model: "DCP-L2550DN".into(),
            device_backend: "brother4".into(),
            match_key: device_match_key("Brother", "DCP-L2550DN"),
            source_value: Some("ADF".into()),
            source_option_name: Some("source".into()),
            source_kind: "Einzug einseitig".into(),
            mode_value: Some("Gray".into()),
            mode_option_name: Some("mode".into()),
            color_mode: "Graustufen".into(),
            resolution: Some(300),
            resolution_option_name: Some("resolution".into()),
            extra: vec![],
        });
        let text = toml::to_string_pretty(&cfg).unwrap();
        let back: Config = toml::from_str(&text).unwrap();
        assert_eq!(cfg, back);
        assert!(back.profile_for_device("brother", "dcp-l2550dn").is_some());
    }

    #[test]
    fn filename_schema() {
        let cfg = Config::default();
        let name = cfg.filename_for_now();
        assert!(name.starts_with("scan_"));
        assert!(name.ends_with(".pdf"));
    }

    #[test]
    fn filename_schema_stays_inside_target_directory() {
        let cfg = Config {
            filename_schema: "../scan_%Y.pdf".into(),
            ..Config::default()
        };
        let name = cfg.filename_for_now();
        assert_eq!(Path::new(&name).components().count(), 1);
        assert!(name.ends_with(".pdf"));
    }

    #[test]
    fn recent_files_keep_the_newest_once() {
        let mut cfg = Config::default();
        let file = |n: usize| PathBuf::from(format!("/scans/{n}.pdf"));
        cfg.remember_files(&(0..7).map(file).collect::<Vec<_>>());
        assert_eq!(cfg.recent_files.len(), RECENT_FILES);
        assert_eq!(cfg.recent_files[0], file(6));
        cfg.remember_files(&[file(4)]);
        assert_eq!(cfg.recent_files[0], file(4));
        assert_eq!(
            cfg.recent_files.iter().filter(|f| **f == file(4)).count(),
            1
        );
    }
}
