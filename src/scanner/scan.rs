//! Scan in eigenem Thread; GUI blockiert nie (auch das Laden der Bilder läuft hier).

use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver};
use std::sync::Arc;
use std::thread::JoinHandle;

use image::DynamicImage;

use crate::error::ScanError;
use crate::scanner::backend::{CancelToken, ScanEvent, ScanRequest, ScannerBackend};
use crate::scanner::blank::ink_fraction;

/// Eine gescannte, bereits geladene Seite.
pub struct ScannedPage {
    pub image: DynamicImage,
    /// Share of dark pixels (`blank::ink_fraction`), for the blank page check.
    pub ink: f64,
    /// What looks wrong with the page (`quality::check`).
    pub issues: Vec<crate::quality::Issue>,
    /// Scanauflösung (für die richtige Seitengröße im PDF).
    pub dpi: u32,
}

/// Ergebnis eines Scan-Threads.
pub enum ScanOutcome {
    /// Gelesene Seiten; `unreadable` zählt Dateien, die sich nicht öffnen ließen.
    Ok {
        pages: Vec<ScannedPage>,
        unreadable: Vec<String>,
    },
    Err(ScanError),
}

/// Handle auf einen laufenden Scan.
pub struct ScanHandle {
    pub cancel: CancelToken,
    pub events: Receiver<ScanEvent>,
    pub result: Receiver<ScanOutcome>,
    pub thread: JoinHandle<()>,
}

/// Startet einen Scan in einem eigenen Thread. Das Temp-Verzeichnis wird danach dort gelöscht.
pub fn spawn_scan(
    backend: Arc<dyn ScannerBackend>,
    request: ScanRequest,
    cancel: CancelToken,
    tidy: crate::image_ops::Tidy,
) -> ScanHandle {
    let (events_tx, events_rx) = channel::<ScanEvent>();
    let (result_tx, result_rx) = channel::<ScanOutcome>();
    let cancel2 = cancel.clone();

    let thread = std::thread::spawn(move || {
        let _ = std::fs::create_dir_all(&request.output_dir);
        let outcome = match backend.scan(&request, cancel2, events_tx.clone()) {
            Ok(paths) => {
                let _ =
                    events_tx.send(ScanEvent::Progress(crate::i18n::t("Loading pages…").into()));
                let mut pages = Vec::new();
                let mut unreadable = Vec::new();
                for path in paths {
                    let name = path
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or("")
                        .to_string();
                    match image::open(&path) {
                        Ok(image) => {
                            let image = tidy.apply(image);
                            let ink = ink_fraction(&image);
                            let blank = crate::scanner::blank::is_blank(
                                ink,
                                crate::scanner::blank::DEFAULT_THRESHOLD_PERCENT,
                            );
                            let issues = crate::quality::check(
                                &image,
                                request.resolution.unwrap_or(300),
                                blank,
                            );
                            let dpi = request.resolution.unwrap_or(300);
                            pages.push(ScannedPage {
                                image,
                                ink,
                                dpi,
                                issues,
                            });
                        }
                        Err(error) => unreadable.push(format!("{name}: {error}")),
                    }
                }
                ScanOutcome::Ok { pages, unreadable }
            }
            Err(e) => ScanOutcome::Err(e),
        };
        let _ = std::fs::remove_dir_all(&request.output_dir);
        let _ = result_tx.send(outcome);
    });

    ScanHandle {
        cancel,
        events: events_rx,
        result: result_rx,
        thread,
    }
}

/// Erzeugt ein eindeutiges Temp-Verzeichnis für einen Scan.
pub fn make_temp_dir() -> std::io::Result<PathBuf> {
    let base = std::env::temp_dir().join("papercrab");
    std::fs::create_dir_all(&base)?;
    // The counter keeps two scans started in the same millisecond apart.
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let uniq = format!(
        "scan-{}-{}-{}",
        std::process::id(),
        chrono::Utc::now().timestamp_millis(),
        NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    );
    let dir = base.join(uniq);
    std::fs::create_dir_all(&dir)?;
    Ok(dir)
}
