//! PDF-Erstellung: eigener PDF-Schreiber, optional danach ocrmypdf für die Texterkennung.
//!
//! Die Seiten werden ohne Umrechnung eingebettet: Farbe/Graustufen als JPEG
//! (DCTDecode), reines Schwarzweiß verlustfrei als 1-Bit-Bild (FlateDecode). Jede Seite ist so
//! groß wie ihr Scan bei seiner Auflösung, eine A4-Seite bleibt also A4.

use std::fs::OpenOptions;
use std::io::Write;
use std::path::{Path, PathBuf};

use image::codecs::jpeg::JpegEncoder;
use image::DynamicImage;

use crate::error::PdfError;

pub const OCRMYPDF_PKG: &str = "ocrmypdf";

/// Status eines externen Tools.
#[derive(Clone, Debug)]
pub struct ToolStatus {
    pub name: &'static str,
    pub present: bool,
    pub package: &'static str,
    pub hint: String,
}

/// Prüft ob ein Programm im PATH ist.
pub fn tool_present(name: &str) -> bool {
    crate::command(name).arg("--version").output().is_ok()
}

/// How to install a package on this system, shown when a tool is missing.
pub fn install_hint(linux_arch: &str, macos: &str, windows: &str) -> String {
    if cfg!(target_os = "windows") {
        windows.into()
    } else if cfg!(target_os = "macos") {
        format!("brew install {macos}")
    } else {
        format!("Arch: pacman -S {linux_arch}")
    }
}

/// The external tools: the scanner tool where scanning goes through one (SANE's `scanimage`,
/// not on Windows), and ocrmypdf for searchable PDFs.
pub fn check_tools() -> Vec<ToolStatus> {
    let mut tools = Vec::new();
    if !cfg!(target_os = "windows") {
        tools.push(ToolStatus {
            name: "scanimage",
            present: tool_present("scanimage"),
            package: "sane",
            hint: install_hint("sane sane-airscan", "sane-backends", ""),
        });
    }
    tools.push(ToolStatus {
        name: "ocrmypdf",
        present: tool_present("ocrmypdf"),
        package: OCRMYPDF_PKG,
        hint: install_hint(
            "ocrmypdf tesseract-data-eng tesseract-data-deu",
            "ocrmypdf tesseract-lang",
            "OCR (optional): https://ocrmypdf.readthedocs.io/en/latest/installation.html#installing-on-windows",
        ),
    });
    tools
}

/// How strongly color and grayscale pages are compressed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Quality {
    /// Small files; fine for text, visible in photos.
    Small,
    /// The usual archive quality for document scans.
    #[default]
    Normal,
    /// Close to the scan; large files.
    High,
}

impl Quality {
    fn jpeg(self) -> u8 {
        match self {
            Quality::Small => 60,
            Quality::Normal => 90,
            Quality::High => 97,
        }
    }
}

#[derive(Clone, Debug)]
pub struct PdfOptions {
    /// OCR an (ocrmypdf).
    pub ocr_enabled: bool,
    /// OCR-Sprache, Default "deu".
    pub ocr_language: String,
    /// Titel-Metadaten (optional).
    pub title: Option<String>,
    pub quality: Quality,
    /// Write the archival format PDF/A (through ocrmypdf, also without OCR).
    pub pdfa: bool,
    /// With OCR: turn pages that were scanned upside down or sideways the right way up.
    pub rotate_pages: bool,
    /// With OCR: hand back the recognized text.
    pub want_text: bool,
}

impl Default for PdfOptions {
    fn default() -> Self {
        Self {
            ocr_enabled: false,
            ocr_language: "deu".into(),
            title: None,
            quality: Quality::Normal,
            pdfa: false,
            rotate_pages: false,
            want_text: false,
        }
    }
}

/// How sure the orientation check has to be before a page is turned (ocrmypdf's default is
/// 14, which leaves short letters upside down).
const ROTATE_CONFIDENCE: &str = "8";

/// Eine Seite, fertig zum Einbetten.
struct PageImage {
    width: u32,
    height: u32,
    /// `/DeviceGray` oder `/DeviceRGB`.
    color_space: &'static str,
    bits: u8,
    /// `/DCTDecode` (JPEG) oder `/FlateDecode`.
    filter: &'static str,
    data: Vec<u8>,
}

/// Reines Schwarzweiß (nur 0 und 255) wird verlustfrei 1-Bit, alles andere JPEG: PNG o. ä.
/// wäre pro Farbseite oft 10–25 MB groß.
fn encode_page(image: &DynamicImage, quality: Quality) -> Result<PageImage, PdfError> {
    let (width, height) = (image.width(), image.height());
    if let DynamicImage::ImageLuma8(gray) = image {
        if gray.pixels().all(|p| p.0[0] == 0 || p.0[0] == 255) {
            // 1 Bit pro Pixel, Zeilen auf ganze Bytes aufgefüllt; in /DeviceGray ist 1 weiß.
            let row_bytes = (width as usize).div_ceil(8);
            let mut packed = vec![0u8; row_bytes * height as usize];
            for (x, y, p) in gray.enumerate_pixels() {
                if p.0[0] == 255 {
                    packed[y as usize * row_bytes + x as usize / 8] |= 0x80 >> (x % 8);
                }
            }
            return Ok(PageImage {
                width,
                height,
                color_space: "/DeviceGray",
                bits: 1,
                filter: "/FlateDecode",
                data: miniz_oxide::deflate::compress_to_vec_zlib(&packed, 9),
            });
        }
    }
    let mut data = Vec::new();
    let mut enc = JpegEncoder::new_with_quality(&mut data, quality.jpeg());
    let color = image.color().has_color();
    let result = match image {
        DynamicImage::ImageLuma8(gray) => enc.encode_image(gray),
        DynamicImage::ImageRgb8(rgb) => enc.encode_image(rgb),
        other if color => enc.encode_image(&other.to_rgb8()),
        other => enc.encode_image(&other.to_luma8()),
    };
    result.map_err(|e| PdfError::Other(format!("JPEG: {e}")))?;
    Ok(PageImage {
        width,
        height,
        color_space: if color { "/DeviceRGB" } else { "/DeviceGray" },
        bits: 8,
        filter: "/DCTDecode",
        data,
    })
}

/// Text für ein PDF-String-Literal: Klammern und Backslash maskiert, nur ASCII.
fn pdf_text(s: &str) -> String {
    s.chars()
        .map(|c| match c {
            '(' | ')' | '\\' => format!("\\{c}"),
            c if c.is_ascii() && !c.is_ascii_control() => c.to_string(),
            _ => "?".into(),
        })
        .collect()
}

/// Schreibt die Seiten (Bild + Scanauflösung in dpi) als PDF.
fn write_pdf(
    pages: &[(DynamicImage, u32)],
    title: Option<&str>,
    quality: Quality,
) -> Result<Vec<u8>, PdfError> {
    let mut out: Vec<u8> = b"%PDF-1.4\n%\xe2\xe3\xcf\xd3\n".to_vec();
    let mut offsets: Vec<usize> = Vec::new();
    let mut object = |out: &mut Vec<u8>, body: &[u8]| {
        offsets.push(out.len());
        out.extend_from_slice(format!("{} 0 obj\n", offsets.len()).as_bytes());
        out.extend_from_slice(body);
        out.extend_from_slice(b"\nendobj\n");
    };
    // Objekte: 1 Katalog, 2 Seitenbaum, 3 Info, dann je Seite: Seite, Inhalt, Bild.
    let page_ids: Vec<usize> = (0..pages.len()).map(|i| 4 + i * 3).collect();
    object(&mut out, b"<< /Type /Catalog /Pages 2 0 R >>");
    let kids: Vec<String> = page_ids.iter().map(|id| format!("{id} 0 R")).collect();
    object(
        &mut out,
        format!(
            "<< /Type /Pages /Kids [ {} ] /Count {} >>",
            kids.join(" "),
            pages.len()
        )
        .as_bytes(),
    );
    let title = title
        .map(|t| format!(" /Title ({})", pdf_text(t)))
        .unwrap_or_default();
    object(
        &mut out,
        format!("<< /Producer (Papercrab){title} >>").as_bytes(),
    );
    for ((image, dpi), id) in pages.iter().zip(&page_ids) {
        let page = encode_page(image, quality)?;
        let dpi = (*dpi).max(1) as f64;
        let (w, h) = (
            page.width as f64 * 72.0 / dpi,
            page.height as f64 * 72.0 / dpi,
        );
        object(
            &mut out,
            format!(
                "<< /Type /Page /Parent 2 0 R /MediaBox [ 0 0 {w} {h} ] \
                 /Resources << /XObject << /Im0 {} 0 R >> >> /Contents {} 0 R >>",
                id + 2,
                id + 1
            )
            .as_bytes(),
        );
        let content = format!("q\n{w} 0 0 {h} 0 0 cm\n/Im0 Do\nQ");
        object(
            &mut out,
            format!(
                "<< /Length {} >>\nstream\n{content}\nendstream",
                content.len()
            )
            .as_bytes(),
        );
        let mut body = format!(
            "<< /Type /XObject /Subtype /Image /Width {} /Height {} /ColorSpace {} \
             /BitsPerComponent {} /Filter {} /Length {} >>\nstream\n",
            page.width,
            page.height,
            page.color_space,
            page.bits,
            page.filter,
            page.data.len()
        )
        .into_bytes();
        body.extend_from_slice(&page.data);
        body.extend_from_slice(b"\nendstream");
        object(&mut out, &body);
    }
    let xref = out.len();
    out.extend_from_slice(
        format!("xref\n0 {}\n0000000000 65535 f \n", offsets.len() + 1).as_bytes(),
    );
    for offset in &offsets {
        out.extend_from_slice(format!("{offset:010} 00000 n \n").as_bytes());
    }
    out.extend_from_slice(
        format!(
            "trailer\n<< /Size {} /Root 1 0 R /Info 3 0 R >>\nstartxref\n{xref}\n%%EOF\n",
            offsets.len() + 1
        )
        .as_bytes(),
    );
    Ok(out)
}

/// Erstellt das PDF aus den Seiten (Bild + Scanauflösung), mit OCR durchsuchbar, wenn gewünscht.
/// Returns the recognized text when `opts.want_text` and OCR are on.
pub fn create_pdf(
    pages: &[(DynamicImage, u32)],
    output: &Path,
    opts: &PdfOptions,
) -> Result<Option<String>, PdfError> {
    if pages.is_empty() {
        return Err(PdfError::NoPages);
    }
    // ocrmypdf does the text recognition, and the conversion to PDF/A.
    let through_ocrmypdf = opts.ocr_enabled || opts.pdfa;
    if through_ocrmypdf && !tool_present("ocrmypdf") {
        return Err(PdfError::ToolMissing(
            "ocrmypdf".into(),
            OCRMYPDF_PKG.into(),
        ));
    }
    let pdf = write_pdf(pages, opts.title.as_deref(), opts.quality)?;
    if !through_ocrmypdf {
        std::fs::write(output, pdf)?;
        return Ok(None);
    }
    let raw = output.with_extension("raw.pdf");
    let sidecar = output.with_extension("txt");
    std::fs::write(&raw, pdf)?;
    let mut cmd = crate::command("ocrmypdf");
    // The language also when no text is read: ocrmypdf checks that its data is installed.
    cmd.arg("--language").arg(&opts.ocr_language);
    cmd.args([
        "--output-type",
        if opts.pdfa || opts.ocr_enabled {
            "pdfa"
        } else {
            "pdf"
        },
    ]);
    if opts.ocr_enabled {
        cmd.arg("--skip-text"); // schon durchsuchbare Seiten nicht neu OCR-en
        if opts.rotate_pages {
            cmd.args([
                "--rotate-pages",
                "--rotate-pages-threshold",
                ROTATE_CONFIDENCE,
            ]);
        }
        if opts.want_text {
            cmd.arg("--sidecar").arg(&sidecar);
        }
    } else {
        // No time for the text recognition: only the conversion.
        cmd.args(["--tesseract-timeout", "0"]);
    }
    let result = cmd.arg(&raw).arg(output).output();
    let _ = std::fs::remove_file(&raw);
    let text = std::fs::read_to_string(&sidecar).ok();
    let _ = std::fs::remove_file(&sidecar);
    let out = result.map_err(PdfError::Io)?;
    if !out.status.success() {
        return Err(PdfError::OcrMyPdf(
            String::from_utf8_lossy(&out.stderr).trim().to_string(),
        ));
    }
    Ok(text)
}

/// A file name from a document's text: its date and its first line, as
/// `2026-03-12_Stadtwerke_Musterstadt_GmbH.pdf`. `None` when the text has neither.
pub fn name_from_text(text: &str) -> Option<String> {
    let date = date_in(text);
    let title = text
        .lines()
        .map(|line| {
            // Letters, digits and spaces only, so it is a file name everywhere.
            let clean: String = line
                .chars()
                .map(|c| if c.is_alphanumeric() { c } else { ' ' })
                .collect();
            clean.split_whitespace().collect::<Vec<_>>().join("_")
        })
        .find(|line| line.chars().filter(|c| c.is_alphabetic()).count() >= 6)
        .map(|line| line.chars().take(40).collect::<String>())
        .map(|line| line.trim_end_matches('_').to_string());
    match (date, title) {
        (None, None) => None,
        (Some(date), None) => Some(format!("{date}.pdf")),
        (None, Some(title)) => Some(format!("{title}.pdf")),
        (Some(date), Some(title)) => Some(format!("{date}_{title}.pdf")),
    }
}

/// The first date in the text, as `yyyy-mm-dd`: `12.03.2026`, `12/03/2026` (day first),
/// `2026-03-12`, `12. März 2026`, `March 12, 2026`.
fn date_in(text: &str) -> Option<String> {
    const MONTHS: [&[&str]; 12] = [
        &["jan"],
        &["feb"],
        &["mär", "mar"],
        &["apr"],
        &["mai", "may"],
        &["jun"],
        &["jul"],
        &["aug"],
        &["sep"],
        &["okt", "oct"],
        &["nov"],
        &["dez", "dec"],
    ];
    let month_named = |word: &str| {
        let word = word.to_lowercase();
        MONTHS
            .iter()
            .position(|names| names.iter().any(|n| word.starts_with(n)))
            .map(|i| i as u32 + 1)
    };
    let valid = |y: u32, m: u32, d: u32| {
        ((1900..=2100).contains(&y) && (1..=12).contains(&m) && (1..=31).contains(&d))
            .then(|| format!("{y:04}-{m:02}-{d:02}"))
    };
    // Words, with the punctuation around numbers kept as separators.
    let words: Vec<&str> = text.split_whitespace().collect();
    for (i, word) in words.iter().enumerate() {
        let word = word.trim_matches(|c: char| !c.is_alphanumeric());
        let numbers: Vec<u32> = word
            .split(['.', '/', '-'])
            .map(|p| p.parse().unwrap_or(u32::MAX))
            .collect();
        if let [a, b, c] = numbers[..] {
            // 2026-03-12, or day first.
            if let Some(date) = valid(a, b, c).or_else(|| valid(c, b, a)) {
                return Some(date);
            }
        }
        // "12. März 2026" and "March 12, 2026".
        let number = |w: &&str| {
            w.trim_matches(|c: char| !c.is_ascii_digit())
                .parse::<u32>()
                .ok()
        };
        if let (Some(next), Some(year)) = (words.get(i + 1), words.get(i + 2).and_then(number)) {
            let date = match (number(&word), month_named(next)) {
                (Some(day), Some(month)) => valid(year, month, day),
                _ => month_named(word).and_then(|month| valid(year, month, number(next)?)),
            };
            if date.is_some() {
                return date;
            }
        }
    }
    None
}

/// `path` with `-<number>` before its extension (`scan.pdf` → `scan-2.pdf`), for the PDFs of
/// a split stack; unchanged without a number.
pub fn numbered(path: &Path, number: Option<usize>) -> PathBuf {
    let Some(number) = number else {
        return path.to_path_buf();
    };
    let stem = path.file_stem().unwrap_or_default().to_string_lossy();
    let name = match path.extension() {
        Some(ext) => format!("{stem}-{number}.{}", ext.to_string_lossy()),
        None => format!("{stem}-{number}"),
    };
    path.with_file_name(name)
}

/// Sendet ein PDF in einen Paperless-ngx-Consume-Ordner, ohne vorhandene Dateien zu überschreiben.
pub fn send_to_paperless(pdf: &Path, consume_dir: &Path) -> Result<PathBuf, PdfError> {
    std::fs::create_dir_all(consume_dir)?;
    let file_name = pdf
        .file_name()
        .map(|name| name.to_os_string())
        .unwrap_or_else(|| "scan.pdf".into());
    let stem = Path::new(&file_name)
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or("scan")
        .to_string();
    let extension = Path::new(&file_name)
        .extension()
        .and_then(|extension| extension.to_str())
        .unwrap_or("pdf")
        .to_string();

    for suffix in 0..10_000 {
        let name = if suffix == 0 {
            file_name.clone()
        } else {
            format!("{stem}-{suffix}.{extension}").into()
        };
        let destination = consume_dir.join(name);
        match OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&destination)
        {
            Ok(mut output) => {
                let mut input = std::fs::File::open(pdf)?;
                if let Err(error) = std::io::copy(&mut input, &mut output) {
                    let _ = std::fs::remove_file(&destination);
                    return Err(error.into());
                }
                if let Err(error) = output.flush() {
                    let _ = std::fs::remove_file(&destination);
                    return Err(error.into());
                }
                return Ok(destination);
            }
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error.into()),
        }
    }
    Err(PdfError::Other(
        crate::i18n::t("No free file name in the consume folder.").into(),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn find(haystack: &[u8], needle: &[u8]) -> usize {
        haystack
            .windows(needle.len())
            .position(|w| w == needle)
            .expect("in the PDF")
    }

    /// The parts of a PDF a reader needs to open it: every xref entry points at its object.
    /// Offsets are bytes, so this reads the bytes (a lossy string would shift them).
    fn assert_valid_structure(pdf: &[u8]) {
        let sx = pdf.len() - 64 + find(&pdf[pdf.len() - 64..], b"startxref\n") + 10;
        let startxref: usize = std::str::from_utf8(&pdf[sx..])
            .unwrap()
            .lines()
            .next()
            .unwrap()
            .parse()
            .unwrap();
        let xref = std::str::from_utf8(&pdf[startxref..sx]).unwrap();
        assert!(xref.starts_with("xref\n"));
        let entries: Vec<&str> = xref
            .lines()
            .skip(3) // "xref", "0 N", the free entry 0
            .take_while(|l| l.ends_with(" n "))
            .collect();
        assert!(!entries.is_empty());
        for (i, entry) in entries.iter().enumerate() {
            let offset: usize = entry[..10].parse().unwrap();
            let expected = format!("{} 0 obj", i + 1);
            assert!(
                pdf[offset..].starts_with(expected.as_bytes()),
                "object {}",
                i + 1
            );
        }
    }

    #[test]
    fn pages_keep_their_size_and_are_embedded_by_kind() {
        let mut bw = image::GrayImage::from_pixel(2480, 3508, image::Luma([255]));
        bw.put_pixel(3, 4, image::Luma([0]));
        let gray = image::GrayImage::from_pixel(20, 10, image::Luma([128]));
        let color = image::RgbImage::from_pixel(30, 10, image::Rgb([200, 10, 10]));
        let pages = vec![
            (DynamicImage::ImageLuma8(bw), 300),
            (DynamicImage::ImageLuma8(gray), 150),
            (DynamicImage::ImageRgb8(color), 100),
        ];
        let pdf = write_pdf(&pages, Some("Brief (Bank)"), Quality::Normal).unwrap();
        assert_valid_structure(&pdf);
        let text = String::from_utf8_lossy(&pdf);
        // A4 at 300 dpi stays A4 (595.2 × 841.92 pt).
        assert!(text.contains("/MediaBox [ 0 0 595.2 841.92 ]"));
        assert!(text.contains("/MediaBox [ 0 0 9.6 4.8 ]"));
        assert!(text.contains("/Count 3"));
        assert!(text.contains("/ColorSpace /DeviceGray /BitsPerComponent 1 /Filter /FlateDecode"));
        assert!(text.contains("/ColorSpace /DeviceGray /BitsPerComponent 8 /Filter /DCTDecode"));
        assert!(text.contains("/ColorSpace /DeviceRGB /BitsPerComponent 8 /Filter /DCTDecode"));
        assert!(text.contains("/Title (Brief \\(Bank\\))"));

        // The 1-bit page decompresses to the packed pixels: white is 1, the dot at (3, 4) is 0.
        let start = find(&pdf, b"/FlateDecode /Length ") + b"/FlateDecode /Length ".len();
        let digits = pdf[start..]
            .iter()
            .take_while(|b| b.is_ascii_digit())
            .count();
        let len: usize = std::str::from_utf8(&pdf[start..start + digits])
            .unwrap()
            .parse()
            .unwrap();
        let stream = start + find(&pdf[start..], b"stream\n") + b"stream\n".len();
        let raw = miniz_oxide::inflate::decompress_to_vec_zlib(&pdf[stream..stream + len]).unwrap();
        let row = 2480usize.div_ceil(8);
        assert_eq!(raw.len(), row * 3508);
        assert_eq!(raw[4 * row], 0b1110_1111);
        assert_eq!(raw[0], 0xff);
    }

    #[test]
    fn split_documents_get_numbered_names() {
        let path = Path::new("/scans/scan_2026.11.30.pdf");
        assert_eq!(numbered(path, None), path);
        assert_eq!(
            numbered(path, Some(2)),
            Path::new("/scans/scan_2026.11.30-2.pdf")
        );
        assert_eq!(numbered(Path::new("scan"), Some(1)), Path::new("scan-1"));
    }

    #[test]
    fn smaller_quality_makes_smaller_files() {
        // A page with some texture, so the compression has something to drop.
        let noisy = image::GrayImage::from_fn(300, 400, |x, y| {
            image::Luma([((x * 7 + y * 13) % 200 + ((x * y) % 50)) as u8])
        });
        let pages = vec![(DynamicImage::ImageLuma8(noisy), 150)];
        let size = |q| write_pdf(&pages, None, q).unwrap().len();
        assert!(size(Quality::Small) < size(Quality::Normal));
        assert!(size(Quality::Normal) < size(Quality::High));
    }

    #[test]
    fn file_names_come_from_the_documents_text() {
        let letter = "Stadtwerke Musterstadt GmbH\n\nMusterstraße 12, 12345 Musterstadt\nMusterstadt, den 12. März 2026\nRechnung Nr. 2026-00417";
        assert_eq!(
            name_from_text(letter).as_deref(),
            Some("2026-03-12_Stadtwerke_Musterstadt_GmbH.pdf")
        );
        assert_eq!(date_in("Datum: 03.11.2025.").as_deref(), Some("2025-11-03"));
        assert_eq!(date_in("on 2024-02-29, we").as_deref(), Some("2024-02-29"));
        assert_eq!(
            date_in("Invoice of March 5, 2026").as_deref(),
            Some("2026-03-05")
        );
        assert_eq!(date_in("dated 7/8/2023").as_deref(), Some("2023-08-07"));
        // Not dates: a phone number, an invoice number, a version.
        assert_eq!(date_in("Tel. 0123/456789, Nr. 2026-00417, v1.2.3"), None);
        assert_eq!(name_from_text("12\n--\n"), None);
        assert_eq!(
            name_from_text("  \n(c) ACME Corp. / Rechnung: 4711 — Kopie für Ihre Unterlagen und noch mehr Text\n").as_deref(),
            Some("c_ACME_Corp_Rechnung_4711_Kopie_für_Ihre.pdf")
        );
    }

    #[test]
    fn no_pages_is_an_error() {
        let out = std::env::temp_dir().join("papercrab-no-pages.pdf");
        assert!(matches!(
            create_pdf(&[], &out, &PdfOptions::default()),
            Err(PdfError::NoPages)
        ));
    }

    #[test]
    fn paperless_copy_never_overwrites() {
        let root = std::env::temp_dir().join(format!("papercrab-pdf-test-{}", std::process::id()));
        let consume = root.join("consume");
        let source = root.join("scan.pdf");
        std::fs::create_dir_all(&consume).unwrap();
        std::fs::write(&source, b"pdf-data").unwrap();

        let first = send_to_paperless(&source, &consume).unwrap();
        let second = send_to_paperless(&source, &consume).unwrap();
        assert_ne!(first, second);
        assert_eq!(std::fs::read(first).unwrap(), b"pdf-data");
        assert_eq!(std::fs::read(second).unwrap(), b"pdf-data");
        let _ = std::fs::remove_dir_all(root);
    }
}
