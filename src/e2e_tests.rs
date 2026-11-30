//! End-to-end tests against SANE's virtual `test` device: the real `scanimage` and `ocrmypdf`,
//! the same path a scan takes in the app (backend → scan thread → blank pages → PDF).
//! ocrmypdf reading our PDF also checks that the PDF writer's output is valid.
//!
//! Ignored by default because they need those tools and SANE's `test` backend, which is off in
//! a normal install. CI runs them; locally:
//!
//! ```sh
//! d=$(mktemp -d); echo test > "$d/dll.conf"
//! SANE_CONFIG_DIR=$d cargo test -- --ignored
//! ```

use std::path::Path;
use std::sync::Arc;

use crate::error::ScanError;
use crate::pdf::{create_pdf, PdfOptions};
use crate::scanner::backend::{CancelToken, Device, OptionOverride, ScanRequest, ScannerBackend};
use crate::scanner::options::{ColorMode, SourceKind};
use crate::scanner::scan::{make_temp_dir, spawn_scan, ScanOutcome, ScannedPage};
use crate::scanner::scanimage::ScanimageBackend;

const DPI: u32 = 50;

fn test_device(backend: &ScanimageBackend) -> Device {
    backend
        .list_devices()
        .expect("scanimage -f")
        .into_iter()
        .find(|d| d.name == "test:0")
        .expect("SANE test backend not enabled: set SANE_CONFIG_DIR to a dir whose dll.conf says `test`")
}

/// A request built the way the UI builds one: option names and values come from the device.
fn request(source: SourceKind, picture: &str) -> ScanRequest {
    let backend = ScanimageBackend::new();
    let device = test_device(&backend);
    let opts = backend.query_options(&device).expect("scanimage -A");
    ScanRequest {
        source_value: Some(opts.source_value_for(source).expect("source value")),
        source_option_name: opts.source_option().map(|o| o.name.clone()),
        mode_value: Some(opts.mode_value_for(ColorMode::Gray).expect("gray mode")),
        mode_option_name: opts.mode_option().map(|o| o.name.clone()),
        resolution: Some(DPI),
        resolution_option_name: opts.resolution_option().map(|o| o.name.clone()),
        extra: vec![OptionOverride {
            name: "test-picture".into(),
            value: picture.into(),
        }],
        output_dir: make_temp_dir().unwrap(),
        batch: source != SourceKind::Flatbed,
        device,
    }
}

fn scan(request: ScanRequest, cancel: CancelToken) -> Result<Vec<ScannedPage>, ScanError> {
    let handle = spawn_scan(
        Arc::new(ScanimageBackend::new()),
        request,
        cancel,
        Default::default(),
    );
    match handle.result.recv().expect("scan thread result") {
        ScanOutcome::Ok { pages, unreadable } => {
            assert!(unreadable.is_empty(), "unreadable pages: {unreadable:?}");
            Ok(pages)
        }
        ScanOutcome::Err(e) => Err(e),
    }
}

fn blank(page: &ScannedPage) -> bool {
    crate::scanner::blank::is_blank(page.ink, crate::scanner::blank::DEFAULT_THRESHOLD_PERCENT)
}

fn pdf_bytes(path: &Path) -> Vec<u8> {
    let bytes = std::fs::read(path).unwrap();
    assert!(bytes.starts_with(b"%PDF"), "not a PDF: {}", path.display());
    bytes
}

#[test]
#[ignore = "needs scanimage with the SANE test backend"]
fn test_device_is_found_and_classified() {
    let backend = ScanimageBackend::new();
    let device = test_device(&backend);
    assert_eq!(device.backend, "test");
    assert_eq!(device.vendor, "Noname");
    assert_eq!(device.model, "frontend-tester");

    let opts = backend.query_options(&device).unwrap();
    assert!(opts.has_flatbed());
    assert!(opts.has_adf());
    assert!(!opts.has_duplex_source());
    let modes = opts.color_modes();
    assert!(modes.contains(&ColorMode::Gray) && modes.contains(&ColorMode::Color));
    assert!(opts.resolutions().contains(&300));
}

#[test]
#[ignore = "needs scanimage with the SANE test backend"]
fn flatbed_scans_exactly_one_page() {
    let pages = scan(
        request(SourceKind::Flatbed, "Solid black"),
        CancelToken::new(),
    )
    .unwrap();
    assert_eq!(pages.len(), 1);
    assert!(!blank(&pages[0]), "a black page is not blank");
    assert_eq!(pages[0].dpi, DPI);
}

#[test]
#[ignore = "needs scanimage with the SANE test backend"]
fn feeder_stack_ends_cleanly_when_the_feeder_runs_empty() {
    // The test device's feeder is "empty" after 10 sheets; that ends the stack, it is no error.
    let pages = scan(
        request(SourceKind::AdfSimplex, "Solid white"),
        CancelToken::new(),
    )
    .unwrap();
    assert_eq!(pages.len(), 10);
    assert!(pages.iter().all(blank), "white pages count as blank");
}

#[test]
#[ignore = "needs scanimage with the SANE test backend"]
fn cancelling_stops_the_scan() {
    let cancel = CancelToken::new();
    cancel.cancel();
    let result = scan(request(SourceKind::AdfSimplex, "Grid"), cancel);
    assert!(
        matches!(result, Err(ScanError::Cancelled)),
        "{:?}",
        result.err()
    );
}

#[test]
#[ignore = "needs scanimage and ocrmypdf"]
fn scanned_pages_become_a_pdf_with_the_right_page_size() {
    let pages = scan(request(SourceKind::Flatbed, "Grid"), CancelToken::new()).unwrap();
    let dir = make_temp_dir().unwrap();
    let files: Vec<_> = pages.iter().map(|p| (p.image.clone(), p.dpi)).collect();

    // The page is as large as the scan at its resolution.
    let (w, h) = (pages[0].image.width(), pages[0].image.height());
    let media_box = format!(
        "/MediaBox [ 0 0 {} {} ]",
        w as f64 * 72.0 / DPI as f64,
        h as f64 * 72.0 / DPI as f64
    );
    let plain = dir.join("plain.pdf");
    create_pdf(&files, &plain, &PdfOptions::default()).unwrap();
    let text = String::from_utf8_lossy(&pdf_bytes(&plain)).into_owned();
    assert!(text.contains(&media_box), "expected {media_box}");

    let ocr = dir.join("ocr.pdf");
    let opts = PdfOptions {
        ocr_enabled: true,
        ocr_language: "deu".into(),
        ..Default::default()
    };
    create_pdf(&files, &ocr, &opts).unwrap();
    pdf_bytes(&ocr);
    let _ = std::fs::remove_dir_all(dir);
}

/// The updater's install step on a download packed like a release: fetched with curl (here
/// from a file:// URL), checked against its digest, installed by its own `install.sh
/// --update` into a throwaway HOME. The packed "binary" is this test binary.
#[test]
#[ignore = "changes HOME for the whole test process"]
fn update_installs_a_download_with_its_own_installer() {
    use crate::update::{install_into, Release};

    let root = make_temp_dir().unwrap();
    let home = root.join("home");
    std::fs::create_dir_all(&home).unwrap();
    // install.sh installs into $HOME; nothing else in this process reads it.
    std::env::set_var("HOME", &home);
    std::env::remove_var("XDG_DATA_HOME");

    let exe = std::env::current_exe().unwrap();
    let packed = std::process::Command::new("linux/package.sh")
        .arg(&exe)
        .arg("9.9.9")
        .arg(root.join("out"))
        .output()
        .unwrap();
    assert!(packed.status.success(), "{packed:?}");
    let archive = String::from_utf8(packed.stdout).unwrap().trim().to_string();
    let sum = std::process::Command::new("sha256sum")
        .arg(&archive)
        .output()
        .unwrap();
    let sum = String::from_utf8(sum.stdout).unwrap();
    let release = |digest: &str| Release {
        version: "9.9.9".into(),
        url: format!("file://{archive}"),
        digest: Some(format!("sha256:{digest}")),
    };

    let damaged = install_into(&release("0000"), &home).unwrap_err();
    assert!(
        damaged.contains("checksum") || damaged.contains("Prüfsumme"),
        "{damaged}"
    );
    assert!(!home.join(".local/lib/papercrab").exists());

    install_into(&release(sum.split_whitespace().next().unwrap()), &home).unwrap();
    let lib = home.join(".local/lib/papercrab");
    assert_eq!(
        std::fs::read(lib.join("papercrab")).unwrap(),
        std::fs::read(&exe).unwrap()
    );
    assert!(
        lib.join("install.sh").is_file(),
        "lets the next update find it"
    );
    assert!(home
        .join(".local/share/applications/papercrab.desktop")
        .is_file());
    let _ = std::fs::remove_dir_all(root);
}

/// A letter scanned upside down, through the real ocrmypdf: the page is turned by its text,
/// the text comes back and names the file, and the PDF is PDF/A. And PDF/A without OCR.
#[test]
#[ignore = "needs ocrmypdf with German and orientation data"]
fn ocr_turns_names_and_archives_a_letter() {
    let dir = make_temp_dir().unwrap();
    let letter = image::open(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/letter_de.png"
    ))
    .unwrap();
    let upside_down = vec![(letter.rotate180(), 150)];

    let opts = PdfOptions {
        ocr_enabled: true,
        ocr_language: "deu".into(),
        rotate_pages: true,
        want_text: true,
        ..Default::default()
    };
    let out = dir.join("letter.pdf");
    let text = create_pdf(&upside_down, &out, &opts)
        .unwrap()
        .expect("text");
    // Readable only if the page was turned.
    assert!(text.contains("Stadtwerke Musterstadt"), "{text}");
    let name = crate::pdf::name_from_text(&text).expect("a name");
    assert!(name.ends_with("_Stadtwerke_Musterstadt_GmbH.pdf"), "{name}");
    assert!(name.starts_with("2026-"), "{name}");
    let bytes = pdf_bytes(&out);
    assert!(bytes.windows(6).any(|w| w == b"pdfaid"), "PDF/A with OCR");

    // Without OCR, PDF/A is a conversion only: no text, but the archive format.
    let plain = PdfOptions {
        ocr_language: "deu".into(),
        pdfa: true,
        ..Default::default()
    };
    let out = dir.join("archive.pdf");
    assert!(create_pdf(&upside_down, &out, &plain).unwrap().is_none());
    assert!(pdf_bytes(&out).windows(6).any(|w| w == b"pdfaid"));
    let _ = std::fs::remove_dir_all(dir);
}

/// Properties and password through the real tools: pdfinfo reads title, author and keywords
/// (also after ocrmypdf rewrote the file), and qpdf opens the protected PDF only with the
/// password. And Tesseract reads a page's text.
#[test]
#[ignore = "needs ocrmypdf, qpdf, pdfinfo and tesseract with German"]
fn properties_password_and_text_with_the_real_tools() {
    let dir = make_temp_dir().unwrap();
    let letter = image::open(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/letter_de.png"
    ))
    .unwrap();
    let pages = vec![(letter.clone(), 150)];
    let run = |program: &str, args: &[&str]| {
        let out = std::process::Command::new(program)
            .args(args)
            .output()
            .unwrap();
        (
            out.status.success(),
            String::from_utf8_lossy(&out.stdout).into_owned(),
        )
    };

    for ocr in [false, true] {
        let opts = PdfOptions {
            ocr_enabled: ocr,
            ocr_language: "deu".into(),
            title: Some("Rechnung März".into()),
            author: Some("Jörg Müller".into()),
            keywords: Some("Strom, 2026".into()),
            ..Default::default()
        };
        let out = dir.join(format!("props-{ocr}.pdf"));
        create_pdf(&pages, &out, &opts).unwrap();
        let (ok, info) = run("pdfinfo", &[out.to_str().unwrap()]);
        assert!(ok, "pdfinfo, ocr {ocr}");
        for expected in ["Rechnung März", "Jörg Müller", "Strom, 2026"] {
            assert!(
                info.contains(expected),
                "ocr {ocr}: {expected} not in\n{info}"
            );
        }
    }

    let protected = dir.join("protected.pdf");
    let opts = PdfOptions {
        password: Some("geheim 123".into()),
        ..Default::default()
    };
    create_pdf(&pages, &protected, &opts).unwrap();
    let path = protected.to_str().unwrap();
    assert!(
        !run("qpdf", &["--check", path]).0,
        "opens without the password"
    );
    assert!(run("qpdf", &["--password=geheim 123", "--check", path]).0);

    let text = crate::pdf::read_text(&letter, "deu").unwrap();
    assert!(text.contains("Stadtwerke Musterstadt"), "{text}");
    let _ = std::fs::remove_dir_all(dir);
}

/// A PDF without text gets one in place, through the real ocrmypdf: same file, now
/// searchable, nothing left beside it. A file that isn't a PDF stays as it was.
#[test]
#[ignore = "needs ocrmypdf with German and pdftotext"]
fn an_archived_pdf_is_made_searchable_in_place() {
    let dir = make_temp_dir().unwrap();
    let letter = image::open(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/letter_de.png"
    ))
    .unwrap();
    let pdf = dir.join("Brief.pdf");
    create_pdf(&[(letter, 150)], &pdf, &PdfOptions::default()).unwrap();
    assert!(crate::archive::pdf_text(&pdf).unwrap().trim().is_empty());

    let text = crate::archive::make_searchable(&pdf, "deu").unwrap();
    assert!(text.contains("Musterstadt"), "{text}");
    assert!(crate::archive::pdf_text(&pdf)
        .unwrap()
        .contains("Musterstadt"));
    let left: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .flatten()
        .map(|e| e.file_name())
        .collect();
    assert_eq!(left, ["Brief.pdf"], "no temporary files left");

    let broken = dir.join("broken.pdf");
    std::fs::write(&broken, b"not a pdf").unwrap();
    assert!(crate::archive::make_searchable(&broken, "deu").is_err());
    assert_eq!(std::fs::read(&broken).unwrap(), b"not a pdf");
    let _ = std::fs::remove_dir_all(dir);
}

/// An invoice read by the real Tesseract gives its payment details, and a GiroCode with them.
#[test]
#[ignore = "needs tesseract with German"]
fn payment_details_from_a_scanned_invoice() {
    let invoice = image::open(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/invoice_de.png"
    ))
    .unwrap();
    let text = crate::pdf::read_text(&invoice, "deu").unwrap();
    let payment = crate::payment::find(&text).unwrap_or_else(|| panic!("nothing in\n{text}"));
    assert_eq!(
        payment.iban.as_deref(),
        Some("DE89 3704 0044 0532 0130 00"),
        "{text}"
    );
    assert_eq!(payment.amount.as_deref(), Some("156.34"), "{text}");
    assert_eq!(payment.due.as_deref(), Some("2026-03-26"), "{text}");
    assert_eq!(payment.reference.as_deref(), Some("2026-00417"), "{text}");
    assert!(crate::payment::epc_payload(&payment).is_some());
}
