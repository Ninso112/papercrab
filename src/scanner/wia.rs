//! Windows backend: Windows Image Acquisition (WIA), through its scripting layer
//! (`WIA.DeviceManager`) in a PowerShell subprocess, the way the SANE backend runs `scanimage`.
//! Every scanner with a Windows driver works, over USB or the network.
//!
//! The script (`wia.ps1`) answers in plain lines: JSON for the device list and options,
//! `PAGE <n>` for each page saved during a scan, `ERROR <hresult> <message>` when WIA fails.
//! Parsing that, and mapping the app's choices to WIA's property values, is plain Rust below,
//! tested on every platform.

use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc::{channel, Sender};
use std::time::Duration;

use crate::error::ScanError;
use crate::scanner::backend::{CancelToken, Device, ScanEvent, ScanRequest, ScannerBackend};
use crate::scanner::options::{
    classify_color_mode, classify_source_value, ColorMode, DeviceOptions, OptionValue, ScanOption,
    SourceKind,
};

const SCRIPT: &str = include_str!("wia.ps1");

/// WIA_DPS_DOCUMENT_HANDLING_SELECT / _CAPABILITIES flags.
const FEEDER: u32 = 0x1;
const FLATBED: u32 = 0x2;
const DUPLEX: u32 = 0x4;

/// WIA_IPS_CUR_INTENT image types.
const INTENT_COLOR: u32 = 0x1;
const INTENT_GRAY: u32 = 0x2;
const INTENT_TEXT: u32 = 0x4;

/// Option names as the rest of the app sees them, like scanimage's.
const SOURCE: &str = "source";
const MODE: &str = "mode";
const RESOLUTION: &str = "resolution";

const SOURCE_FLATBED: &str = "Flatbed";
const SOURCE_FEEDER: &str = "Feeder";
const SOURCE_DUPLEX: &str = "Feeder Duplex";
const MODE_COLOR: &str = "Color";
const MODE_GRAY: &str = "Gray";
const MODE_BW: &str = "Black & White";

#[derive(Clone, Copy, Debug, Default)]
pub struct WiaBackend;

/// The device list as `wia.ps1 list` prints it.
pub fn parse_devices(json: &str) -> Result<Vec<Device>, ScanError> {
    let list: serde_json::Value =
        serde_json::from_str(json.trim()).map_err(|e| ScanError::Scanner(format!("WIA: {e}")))?;
    let text = |v: &serde_json::Value| v.as_str().unwrap_or_default().trim().to_string();
    Ok(list
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default()
        .iter()
        .map(|d| Device {
            name: text(&d["id"]),
            backend: "wia".into(),
            vendor: text(&d["vendor"]),
            model: text(&d["name"]),
            extra: String::new(),
        })
        .filter(|d| !d.name.is_empty())
        .collect())
}

/// A device's options from `wia.ps1 options`, in the shape the app reads from `scanimage -A`.
pub fn parse_options(json: &str) -> Result<DeviceOptions, ScanError> {
    let o: serde_json::Value =
        serde_json::from_str(json.trim()).map_err(|e| ScanError::Scanner(format!("WIA: {e}")))?;
    let handling = o["handling"].as_u64().unwrap_or(0) as u32;
    let mut sources = Vec::new();
    // A device that reports nothing is a flatbed.
    if handling & FLATBED != 0 || handling & (FEEDER | DUPLEX) == 0 {
        sources.push(SOURCE_FLATBED.to_string());
    }
    if handling & FEEDER != 0 {
        sources.push(SOURCE_FEEDER.to_string());
    }
    if handling & DUPLEX != 0 {
        sources.push(SOURCE_DUPLEX.to_string());
    }

    let current = o["res_current"].as_f64();
    let list: Vec<String> = o["resolutions"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default()
        .iter()
        .filter_map(|v| v.as_f64())
        .map(|v| (v as u32).to_string())
        .collect();
    let resolution = match (o["res_min"].as_f64(), o["res_max"].as_f64()) {
        _ if !list.is_empty() => OptionValue::Choice {
            current: current.map(|c| (c as u32).to_string()),
            values: list,
        },
        (Some(min), Some(max)) if max >= min => OptionValue::Range {
            min,
            max,
            step: o["res_step"].as_f64(),
            current,
            integer: true,
            unit: Some("dpi".into()),
        },
        _ => OptionValue::Inactive,
    };

    let option = |name: &str, description: &str, value| ScanOption {
        name: name.into(),
        description: description.into(),
        value,
    };
    Ok(DeviceOptions {
        options: vec![
            option(
                SOURCE,
                "Scan source",
                OptionValue::Choice {
                    current: sources.first().cloned(),
                    values: sources,
                },
            ),
            option(
                MODE,
                "Scan mode",
                OptionValue::Choice {
                    values: vec![MODE_COLOR.into(), MODE_GRAY.into(), MODE_BW.into()],
                    current: Some(MODE_COLOR.into()),
                },
            ),
            option(RESOLUTION, "Resolution", resolution),
        ],
        raw: serde_json::to_string_pretty(&o).unwrap_or_default(),
    })
}

/// WIA's document handling flags for a source the app picked.
fn source_flags(value: Option<&str>) -> u32 {
    match value.map(classify_source_value) {
        Some(SourceKind::AdfDuplex) => FEEDER | DUPLEX,
        Some(SourceKind::AdfSimplex) => FEEDER,
        _ => FLATBED,
    }
}

/// WIA's image intent for a color mode the app picked.
fn intent(value: Option<&str>) -> u32 {
    match value.map(classify_color_mode) {
        Some(ColorMode::Gray) => INTENT_GRAY,
        Some(ColorMode::Lineart) => INTENT_TEXT,
        _ => INTENT_COLOR,
    }
}

/// A WIA error (`ERROR <hresult> <message>` from the script) as the app's error.
pub fn classify_error(line: &str) -> ScanError {
    let rest = line.trim().trim_start_matches("ERROR").trim();
    let (code, message) = rest.split_once(' ').unwrap_or((rest, ""));
    match code.to_ascii_uppercase().as_str() {
        "80210003" => ScanError::EmptyFeeder,
        "80210002" => ScanError::PaperJam,
        "80210006" | "80210007" => ScanError::DeviceBusy(message.into()),
        "NODEVICE" | "80210005" | "80210009" | "8021000C" | "80210015" => {
            ScanError::DeviceNotFound(message.into())
        }
        "80210064" | "800704C7" => ScanError::Cancelled,
        _ => ScanError::Scanner(format!("WIA {code}: {message}").trim().to_string()),
    }
}

/// PowerShell running `wia.ps1` in `mode`; settings go in as environment variables.
fn powershell(mode: &str) -> Command {
    let mut cmd = crate::command("powershell");
    cmd.args([
        "-NoProfile",
        "-NonInteractive",
        "-ExecutionPolicy",
        "Bypass",
    ])
    .args(["-EncodedCommand", &encode(SCRIPT)])
    .env("PAPERCRAB_WIA_MODE", mode)
    .stdin(Stdio::null());
    cmd
}

/// `-EncodedCommand` takes the script as base64 of UTF-16LE, so it needs no quoting.
fn encode(script: &str) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let bytes: Vec<u8> = script.encode_utf16().flat_map(u16::to_le_bytes).collect();
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b = [
            chunk[0],
            *chunk.get(1).unwrap_or(&0),
            *chunk.get(2).unwrap_or(&0),
        ];
        let n = (b[0] as u32) << 16 | (b[1] as u32) << 8 | b[2] as u32;
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(ALPHABET[(n >> (18 - 6 * i) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// Runs the script to the end; its output, or the error it reported.
fn run(mut cmd: Command) -> Result<String, ScanError> {
    let out = cmd.output().map_err(|e| match e.kind() {
        std::io::ErrorKind::NotFound => {
            ScanError::ToolMissing("powershell".into(), "Windows PowerShell".into())
        }
        _ => ScanError::Io(e),
    })?;
    let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
    if let Some(error) = stdout.lines().find(|l| l.starts_with("ERROR")) {
        return Err(classify_error(error));
    }
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        return Err(ScanError::Scanner(format!("WIA: {}", err.trim())));
    }
    Ok(stdout)
}

/// The scanned pages in the output folder, in page order.
fn pages_in(dir: &Path) -> Vec<PathBuf> {
    let number = |p: &PathBuf| {
        p.file_stem()
            .and_then(|s| s.to_str())
            .and_then(|s| s.strip_prefix("page_"))
            .and_then(|n| n.parse::<u64>().ok())
    };
    let mut pages: Vec<PathBuf> = std::fs::read_dir(dir)
        .map(|rd| rd.flatten().map(|e| e.path()).collect())
        .unwrap_or_default();
    pages.retain(|p| number(p).is_some());
    pages.sort_by_key(number);
    pages
}

impl ScannerBackend for WiaBackend {
    fn list_devices(&self) -> Result<Vec<Device>, ScanError> {
        parse_devices(&run(powershell("list"))?)
    }

    fn query_options(&self, device: &Device) -> Result<DeviceOptions, ScanError> {
        let mut cmd = powershell("options");
        cmd.env("PAPERCRAB_WIA_DEVICE", &device.name);
        parse_options(&run(cmd)?)
    }

    fn scan(
        &self,
        request: &ScanRequest,
        cancel: CancelToken,
        events: Sender<ScanEvent>,
    ) -> Result<Vec<PathBuf>, ScanError> {
        std::fs::create_dir_all(&request.output_dir)?;
        let _ = events.send(ScanEvent::Progress(tf!(
            "Opening {}…",
            "Öffne {}…",
            request.device.label()
        )));
        let source = source_flags(request.source_value.as_deref());
        let mut cmd = powershell("scan");
        cmd.env("PAPERCRAB_WIA_DEVICE", &request.device.name)
            .env("PAPERCRAB_WIA_SOURCE", source.to_string())
            .env(
                "PAPERCRAB_WIA_INTENT",
                intent(request.mode_value.as_deref()).to_string(),
            )
            .env(
                "PAPERCRAB_WIA_RESOLUTION",
                request
                    .resolution
                    .map(|r| r.to_string())
                    .unwrap_or_default(),
            )
            .env("PAPERCRAB_WIA_OUT", &request.output_dir)
            // A flatbed scans one page; a single page from the feeder stops after one too.
            .env(
                "PAPERCRAB_WIA_ONE",
                if request.batch && source != FLATBED {
                    "0"
                } else {
                    "1"
                },
            )
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut child = cmd.spawn().map_err(|e| match e.kind() {
            std::io::ErrorKind::NotFound => {
                ScanError::ToolMissing("powershell".into(), "Windows PowerShell".into())
            }
            _ => ScanError::Io(e),
        })?;

        let (lines_tx, lines) = channel::<String>();
        let stdout = child.stdout.take().expect("stdout piped");
        let reader = std::thread::spawn(move || {
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                let _ = lines_tx.send(line);
            }
        });

        let mut error = None;
        let status = loop {
            if cancel.is_cancelled() {
                // WIA has no gentle stop from outside; the driver cancels when the process ends.
                let _ = child.kill();
                let _ = child.wait();
                let _ = reader.join();
                return Err(ScanError::Cancelled);
            }
            while let Ok(line) = lines.try_recv() {
                if let Some(n) = line.strip_prefix("PAGE ") {
                    let n: usize = n.trim().parse().unwrap_or(1);
                    let _ = events.send(ScanEvent::Page { index: n - 1 });
                    let _ = events.send(ScanEvent::Progress(tf!(
                        "Page {} scanned…",
                        "Seite {} gescannt…",
                        n
                    )));
                } else if line.starts_with("ERROR") {
                    error = Some(classify_error(&line));
                }
            }
            match child.try_wait()? {
                Some(status) => break status,
                None => std::thread::sleep(Duration::from_millis(50)),
            }
        };
        let _ = reader.join();
        while let Ok(line) = lines.try_recv() {
            if line.starts_with("ERROR") {
                error = Some(classify_error(&line));
            }
        }
        let pages = pages_in(&request.output_dir);
        match error {
            // The feeder ran empty after the last sheet: the stack is done.
            Some(ScanError::EmptyFeeder) if !pages.is_empty() => {}
            Some(error) => return Err(error),
            None if !status.success() => {
                let mut err = String::new();
                if let Some(mut stderr) = child.stderr.take() {
                    let _ = std::io::Read::read_to_string(&mut stderr, &mut err);
                }
                return Err(ScanError::Scanner(format!("WIA: {}", err.trim())));
            }
            None => {}
        }
        if pages.is_empty() {
            return Err(if source == FLATBED {
                ScanError::Scanner("WIA: no image".into())
            } else {
                ScanError::EmptyFeeder
            });
        }
        let _ = events.send(ScanEvent::Progress(tf!(
            "Done: {} page(s).",
            "Fertig: {} Seite(n).",
            pages.len()
        )));
        Ok(pages)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn devices_come_with_vendor_and_model() {
        let json = r#"[{"id":"{6BDD1FC6-810F-11D0-BEC7-08002BE2092F}\\0001","name":"EPSON ES-60W","vendor":"EPSON"}]"#;
        let devices = parse_devices(json).unwrap();
        assert_eq!(devices.len(), 1);
        assert_eq!(devices[0].backend, "wia");
        assert_eq!(devices[0].vendor, "EPSON");
        assert_eq!(devices[0].model, "EPSON ES-60W");
        assert!(devices[0].name.ends_with("\\0001"));
        assert!(parse_devices("[]").unwrap().is_empty());
    }

    #[test]
    fn options_read_like_scanimage_options() {
        let json = r#"{"handling":7,"resolutions":[100,200,300,600],"res_current":200}"#;
        let opts = parse_options(json).unwrap();
        assert_eq!(
            opts.source_kinds(),
            vec![
                SourceKind::Flatbed,
                SourceKind::AdfSimplex,
                SourceKind::AdfDuplex
            ]
        );
        assert!(opts.has_duplex_source());
        assert_eq!(
            opts.color_modes(),
            vec![ColorMode::Color, ColorMode::Gray, ColorMode::Lineart]
        );
        assert_eq!(opts.resolutions(), vec![100, 200, 300, 600]);
        assert_eq!(opts.current_resolution(), Some(200));

        let range = r#"{"handling":0,"resolutions":[],"res_min":75,"res_max":1200,"res_step":1,"res_current":300}"#;
        let opts = parse_options(range).unwrap();
        assert_eq!(opts.source_kinds(), vec![SourceKind::Flatbed]);
        assert!(opts.resolutions().contains(&300));
    }

    #[test]
    fn choices_map_to_wia_values() {
        assert_eq!(source_flags(Some(SOURCE_DUPLEX)), FEEDER | DUPLEX);
        assert_eq!(source_flags(Some(SOURCE_FEEDER)), FEEDER);
        assert_eq!(source_flags(Some(SOURCE_FLATBED)), FLATBED);
        assert_eq!(source_flags(None), FLATBED);
        assert_eq!(intent(Some(MODE_GRAY)), INTENT_GRAY);
        assert_eq!(intent(Some(MODE_BW)), INTENT_TEXT);
        assert_eq!(intent(Some(MODE_COLOR)), INTENT_COLOR);
    }

    #[test]
    fn wia_errors_become_app_errors() {
        assert!(matches!(
            classify_error("ERROR 80210003 No documents"),
            ScanError::EmptyFeeder
        ));
        assert!(matches!(
            classify_error("ERROR 80210002 Paper jam"),
            ScanError::PaperJam
        ));
        assert!(matches!(
            classify_error("ERROR NODEVICE"),
            ScanError::DeviceNotFound(_)
        ));
        assert!(matches!(
            classify_error("ERROR 80210006 busy"),
            ScanError::DeviceBusy(_)
        ));
        assert!(matches!(
            classify_error("ERROR 80004005 Unspecified"),
            ScanError::Scanner(_)
        ));
    }

    #[test]
    fn encoded_command_is_base64_of_utf16() {
        // "ab" in UTF-16LE is 61 00 62 00.
        assert_eq!(encode("ab"), "YQBiAA==");
        assert_eq!(encode("a"), "YQA=");
        assert_eq!(encode("abc"), "YQBiAGMA");
    }

    /// The script runs and WIA answers: no scanner on a test machine, so an empty list.
    #[cfg(windows)]
    #[test]
    fn the_script_lists_this_machines_scanners() {
        let devices = WiaBackend.list_devices().expect("wia.ps1 list");
        assert!(devices.iter().all(|d| d.backend == "wia"));
        assert!(matches!(
            WiaBackend.query_options(&Device {
                name: "no-such-device".into(),
                backend: "wia".into(),
                vendor: String::new(),
                model: String::new(),
                extra: String::new(),
            }),
            Err(ScanError::DeviceNotFound(_))
        ));
    }

    #[test]
    fn pages_are_found_in_page_order() {
        let dir = crate::scanner::scan::make_temp_dir().unwrap();
        for name in ["page_10.png", "page_2.bmp", "page_1.png", "other.txt"] {
            std::fs::write(dir.join(name), b"").unwrap();
        }
        let names: Vec<_> = pages_in(&dir)
            .iter()
            .map(|p| p.file_name().unwrap().to_string_lossy().into_owned())
            .collect();
        assert_eq!(names, ["page_1.png", "page_2.bmp", "page_10.png"]);
        let _ = std::fs::remove_dir_all(dir);
    }
}
