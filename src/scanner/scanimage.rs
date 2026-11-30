//! `scanimage`-Subprozess-Backend (MVP). Später libsane-FFI hinter demselben Trait.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::Sender;
use std::time::Duration;

use crate::error::{classify_scanimage_message, ScanError};
use crate::scanner::backend::{CancelToken, Device, ScanEvent, ScanRequest, ScannerBackend};
use crate::scanner::devices::{parse_formatted_list, LIST_FORMAT};
use crate::scanner::options::{parse_scanimage_a, DeviceOptions};

pub const APP_SCANIMAGE_PKG: &str = "sane";

/// scanimage-Backend.
#[derive(Clone, Debug)]
pub struct ScanimageBackend {
    pub binary: String,
}

impl Default for ScanimageBackend {
    fn default() -> Self {
        Self {
            binary: "scanimage".to_string(),
        }
    }
}

impl ScanimageBackend {
    pub fn new() -> Self {
        Self::default()
    }

    /// Prüft, ob `scanimage` vorhanden ist.
    pub fn check_available(&self) -> Result<(), ScanError> {
        match Command::new(&self.binary).arg("--version").output() {
            Ok(_) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Err(ScanError::ToolMissing(
                self.binary.clone(),
                APP_SCANIMAGE_PKG.to_string(),
            )),
            Err(e) => Err(ScanError::Io(e)),
        }
    }
}

impl ScannerBackend for ScanimageBackend {
    fn list_devices(&self) -> Result<Vec<Device>, ScanError> {
        self.check_available()?;
        // Wie `scanimage -L`, aber mit Trennern, damit Hersteller und Modell sauber getrennt sind.
        let out = Command::new(&self.binary)
            .arg("-f")
            .arg(LIST_FORMAT)
            .output()
            .map_err(|e| match e.kind() {
                std::io::ErrorKind::NotFound => {
                    ScanError::ToolMissing(self.binary.clone(), APP_SCANIMAGE_PKG.to_string())
                }
                _ => ScanError::Io(e),
            })?;
        Ok(parse_formatted_list(&String::from_utf8_lossy(&out.stdout)))
    }

    fn query_options(&self, device: &Device) -> Result<DeviceOptions, ScanError> {
        self.check_available()?;
        let out = Command::new(&self.binary)
            .arg("-d")
            .arg(&device.name)
            .arg("-A")
            .output()
            .map_err(|e| match e.kind() {
                std::io::ErrorKind::NotFound => {
                    ScanError::ToolMissing(self.binary.clone(), APP_SCANIMAGE_PKG.to_string())
                }
                _ => ScanError::Io(e),
            })?;
        // Options come on stdout only. stderr carries warnings ("rounded value of br-x …"),
        // which would otherwise be glued onto the last option's description.
        let stdout = String::from_utf8_lossy(&out.stdout);
        if !out.status.success() && !stdout.contains("--") {
            let err = String::from_utf8_lossy(&out.stderr);
            let msg = if err.trim().is_empty() { stdout } else { err };
            return Err(classify_scanimage_message(&msg));
        }
        Ok(parse_scanimage_a(&stdout))
    }

    fn scan(
        &self,
        request: &ScanRequest,
        cancel: CancelToken,
        events: Sender<ScanEvent>,
    ) -> Result<Vec<PathBuf>, ScanError> {
        self.check_available()?;
        std::fs::create_dir_all(&request.output_dir)?;

        let _ = events.send(ScanEvent::Progress(tf!(
            "Opening {}…",
            "Öffne {}…",
            request.device.label()
        )));

        let format = "pnm";
        let args = build_scanimage_args(request, format);

        let mut child: Child = Command::new(&self.binary)
            .args(&args)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| match e.kind() {
                std::io::ErrorKind::NotFound => {
                    ScanError::ToolMissing(self.binary.clone(), APP_SCANIMAGE_PKG.to_string())
                }
                _ => ScanError::Io(e),
            })?;

        let mut stderr = child.stderr.take().expect("stderr piped");
        let stderr_thread = std::thread::spawn(move || {
            let mut s = String::new();
            let _ = stderr.read_to_string(&mut s);
            s
        });

        // stdout: im Batch-Modus leer; im Einzelmodus Bild-Bytes. Wir nutzen --batch -> Dateien.
        let mut stdout = child.stdout.take().expect("stdout piped");
        let stdout_thread = std::thread::spawn(move || {
            let mut buf = Vec::new();
            let _ = stdout.read_to_end(&mut buf);
            buf
        });

        let mut known_pages: usize = 0;
        // Polling-Schleife: Fortschritt + Abbruch.
        let status = loop {
            if cancel.is_cancelled() {
                stop_gently(&mut child);
                let _ = stderr_thread.join();
                let _ = stdout_thread.join();
                return Err(ScanError::Cancelled);
            }
            match child.try_wait() {
                Ok(Some(status)) => break status,
                Ok(None) => {
                    // neue Seiten?
                    let pages = list_pages(&request.output_dir, format);
                    if pages.len() > known_pages {
                        while known_pages < pages.len() {
                            let _ = events.send(ScanEvent::Page { index: known_pages });
                            known_pages += 1;
                        }
                        let _ = events.send(ScanEvent::Progress(tf!(
                            "Page {} scanned…",
                            "Seite {} gescannt…",
                            known_pages
                        )));
                    }
                    std::thread::sleep(Duration::from_millis(50));
                }
                Err(e) => {
                    let _ = child.kill();
                    let _ = stderr_thread.join();
                    let _ = stdout_thread.join();
                    return Err(ScanError::Io(e));
                }
            }
        };

        let stderr_text = stderr_thread.join().unwrap_or_default();
        let _stdout_bytes = stdout_thread.join().unwrap_or_default();

        let mut pages = list_pages(&request.output_dir, format);
        // finalen Rest melden
        while known_pages < pages.len() {
            let _ = events.send(ScanEvent::Page { index: known_pages });
            known_pages += 1;
        }

        let combined_msg = format!(
            "{}\n{}",
            stderr_text,
            String::from_utf8_lossy(&_stdout_bytes)
        );
        let lower = combined_msg.to_lowercase();
        let empty_feeder_msg = lower.contains("document feeder out of documents")
            || lower.contains("no documents")
            || lower.contains("feeder empty")
            || lower.contains("adf empty");

        if !status.success() {
            if cancel.is_cancelled() {
                return Err(ScanError::Cancelled);
            }
            // Einzug leer nach letzter Seite: kein echter Fehler, wenn schon Seiten da sind.
            if empty_feeder_msg && !pages.is_empty() {
                let _ = events.send(ScanEvent::Progress(
                    crate::i18n::t("Feeder empty – stack done.", "Einzug leer – Stapel fertig.")
                        .into(),
                ));
                pages.sort_by_key(|p| page_number(p));
                return Ok(pages);
            }
            return Err(classify_scanimage_message(&combined_msg));
        }

        if pages.is_empty() {
            // Einzug leer von Anfang an.
            if empty_feeder_msg || request.batch {
                return Err(ScanError::EmptyFeeder);
            }
            return Err(classify_scanimage_message(&combined_msg));
        }

        pages.sort_by_key(|p| page_number(p));
        let _ = events.send(ScanEvent::Progress(tf!(
            "Done: {} page(s).",
            "Fertig: {} Seite(n).",
            pages.len()
        )));
        Ok(pages)
    }
}

/// Baut scanimage-Argumente. Nichts hart codiert; Optionsnamen zur Laufzeit übergeben.
pub fn build_scanimage_args(request: &ScanRequest, format: &str) -> Vec<String> {
    let mut args: Vec<String> = Vec::new();
    args.push("-d".into());
    args.push(request.device.name.clone());

    let opt =
        |name: &Option<String>, default: &str| name.clone().unwrap_or_else(|| default.to_string());

    if let Some(src) = &request.source_value {
        let name = opt(&request.source_option_name, "source");
        args.push(option_flag(&name));
        args.push(src.clone());
    }
    if let Some(mode) = &request.mode_value {
        let name = opt(&request.mode_option_name, "mode");
        args.push(option_flag(&name));
        args.push(mode.clone());
    }
    if let Some(res) = request.resolution {
        let name = opt(&request.resolution_option_name, "resolution");
        args.push(option_flag(&name));
        args.push(res.to_string());
    }

    // Extra Overrides (Erweitert). Nicht überschreiben was schon gesetzt.
    for ov in &request.extra {
        args.push(option_flag(&ov.name));
        args.push(ov.value.clone());
    }

    args.push(format!("--format={format}"));

    // `--batch=<dir>/page_%d.<ext>`; scanimage ersetzt %d durch Seitennummer.
    let pattern = request
        .output_dir
        .join(format!("page_%d.{format}"))
        .to_string_lossy()
        .to_string();
    args.push(format!("--batch={pattern}"));
    if !request.batch {
        // Einzelne Seite vom Flachbett.
        args.push("--batch-count=1".into());
    }

    args
}

/// Beendet scanimage per SIGTERM: scanimage ruft dann sane_cancel, der Einzug wirft das Blatt
/// sauber aus. SIGKILL nur, wenn es nach 5 s noch läuft.
fn stop_gently(child: &mut Child) {
    // SAFETY: kill(2) auf die PID unseres eigenen, noch nicht eingesammelten Kindprozesses.
    #[cfg(unix)]
    unsafe {
        libc::kill(child.id() as libc::pid_t, libc::SIGTERM);
    }
    for _ in 0..100 {
        if matches!(child.try_wait(), Ok(Some(_))) {
            return;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    let _ = child.kill();
    let _ = child.wait();
}

/// `--name` for backend options; scanimage's geometry shortcuts are single letters (`-l 10`).
fn option_flag(name: &str) -> String {
    if name.chars().count() == 1 {
        format!("-{name}")
    } else {
        format!("--{name}")
    }
}

fn list_pages(dir: &Path, ext: &str) -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Ok(rd) = std::fs::read_dir(dir) {
        for e in rd.flatten() {
            let p = e.path();
            if p.is_file() {
                let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
                if name.starts_with("page_") && name.ends_with(&format!(".{ext}")) {
                    out.push(p);
                }
            }
        }
    }
    out.sort_by_key(|p| page_number(p));
    out
}

fn page_number(p: &Path) -> u64 {
    p.file_stem()
        .and_then(|s| s.to_str())
        .and_then(|s| s.trim_start_matches("page_").parse::<u64>().ok())
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scanner::backend::OptionOverride;

    fn request() -> ScanRequest {
        ScanRequest {
            device: Device {
                name: "testbackend:bus9;dev2".into(),
                backend: "testbackend".into(),
                vendor: "Test".into(),
                model: "Generic".into(),
                extra: String::new(),
            },
            source_value: Some("Feeder Duplex".into()),
            source_option_name: Some("input-source".into()),
            mode_value: Some("True Gray".into()),
            mode_option_name: Some("scan-mode".into()),
            resolution: Some(300),
            resolution_option_name: Some("x-resolution".into()),
            extra: vec![
                OptionOverride {
                    name: "brightness".into(),
                    value: "10".into(),
                },
                OptionOverride {
                    name: "l".into(),
                    value: "5".into(),
                },
            ],
            output_dir: PathBuf::from("/tmp/papercrab-test"),
            batch: true,
        }
    }

    #[test]
    fn arguments_use_runtime_option_names() {
        let args = build_scanimage_args(&request(), "pnm");
        assert_eq!(&args[..2], &["-d", "testbackend:bus9;dev2"]);
        assert!(args
            .windows(2)
            .any(|pair| pair == ["--input-source", "Feeder Duplex"]));
        assert!(args
            .windows(2)
            .any(|pair| pair == ["--scan-mode", "True Gray"]));
        assert!(args
            .windows(2)
            .any(|pair| pair == ["--x-resolution", "300"]));
        assert!(args.windows(2).any(|pair| pair == ["--brightness", "10"]));
        assert!(args.windows(2).any(|pair| pair == ["-l", "5"]));
        let pattern = PathBuf::from("/tmp/papercrab-test").join("page_%d.pnm");
        assert!(args.contains(&format!("--batch={}", pattern.display())));
    }

    #[test]
    fn single_page_scan_is_limited_to_one_batch_page() {
        let mut request = request();
        request.batch = false;
        let args = build_scanimage_args(&request, "pnm");
        assert!(args.contains(&"--batch-count=1".to_string()));
    }
}
