//! PDF-Erstellung: img2pdf + optional ocrmypdf. Tools zur Laufzeit prüfen.

use std::fs::OpenOptions;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;

use image::codecs::jpeg::{JpegEncoder, PixelDensity};
use image::DynamicImage;

use crate::error::PdfError;

pub const IMG2PDF_PKG: &str = "img2pdf";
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
    Command::new(name).arg("--version").output().is_ok()
}

/// Prüft img2pdf + ocrmypdf + scanimage. Gibt Status zurück.
pub fn check_tools() -> Vec<ToolStatus> {
    vec![
        ToolStatus {
            name: "scanimage",
            present: tool_present("scanimage"),
            package: "sane",
            hint: "Arch: pacman -S sane sane-airscan".into(),
        },
        ToolStatus {
            name: "img2pdf",
            present: tool_present("img2pdf"),
            package: IMG2PDF_PKG,
            hint: "Arch: pacman -S img2pdf".into(),
        },
        ToolStatus {
            name: "ocrmypdf",
            present: tool_present("ocrmypdf"),
            package: OCRMYPDF_PKG,
            hint: "Arch: pacman -S ocrmypdf tesseract-data-deu".into(),
        },
    ]
}

#[derive(Clone, Debug)]
pub struct PdfOptions {
    /// OCR an (ocrmypdf).
    pub ocr_enabled: bool,
    /// OCR-Sprache, Default "deu".
    pub ocr_language: String,
    /// Titel-Metadaten (optional).
    pub title: Option<String>,
}

impl Default for PdfOptions {
    fn default() -> Self {
        Self {
            ocr_enabled: false,
            ocr_language: "deu".into(),
            title: None,
        }
    }
}

/// JPEG-Qualität für Farb-/Graustufenseiten (übliche Archivqualität für Dokumentscans).
const JPEG_QUALITY: u8 = 90;

/// Schreibt eine Seite für img2pdf, mit eingetragener Auflösung – ohne nimmt img2pdf 96 dpi an
/// und eine 300-dpi-A4-Seite würde ~65 cm breit. Reines S/W wird verlustfrei als 1-Bit-PNG
/// gespeichert, Farbe/Graustufen als JPEG (PNG wäre pro Seite oft 10–25 MB groß).
/// Gibt den geschriebenen Pfad zurück (`stem` plus passende Endung).
pub fn write_page_image(image: &DynamicImage, dpi: u32, stem: &Path) -> Result<PathBuf, PdfError> {
    let dpi = dpi.clamp(1, u16::MAX as u32);
    if let DynamicImage::ImageLuma8(gray) = image {
        if gray.pixels().all(|p| p.0[0] == 0 || p.0[0] == 255) {
            let path = stem.with_extension("png");
            let (w, h) = gray.dimensions();
            let row_bytes = (w as usize).div_ceil(8);
            let mut packed = vec![0u8; row_bytes * h as usize];
            for (x, y, p) in gray.enumerate_pixels() {
                if p.0[0] == 255 {
                    packed[y as usize * row_bytes + x as usize / 8] |= 0x80 >> (x % 8);
                }
            }
            let file = std::io::BufWriter::new(std::fs::File::create(&path)?);
            let mut enc = png::Encoder::new(file, w, h);
            enc.set_color(png::ColorType::Grayscale);
            enc.set_depth(png::BitDepth::One);
            let ppm = (dpi as f64 / 0.0254).round() as u32;
            enc.set_pixel_dims(Some(png::PixelDimensions {
                xppu: ppm,
                yppu: ppm,
                unit: png::Unit::Meter,
            }));
            enc.write_header()
                .and_then(|mut writer| writer.write_image_data(&packed))
                .map_err(|e| PdfError::Other(format!("PNG: {e}")))?;
            return Ok(path);
        }
    }
    let path = stem.with_extension("jpg");
    let file = std::io::BufWriter::new(std::fs::File::create(&path)?);
    let mut enc = JpegEncoder::new_with_quality(file, JPEG_QUALITY);
    enc.set_pixel_density(PixelDensity::dpi(dpi as u16));
    let result = match image {
        DynamicImage::ImageLuma8(gray) => enc.encode_image(gray),
        DynamicImage::ImageRgb8(rgb) => enc.encode_image(rgb),
        other if other.color().has_color() => enc.encode_image(&other.to_rgb8()),
        other => enc.encode_image(&other.to_luma8()),
    };
    result.map_err(|e| PdfError::Other(format!("JPEG: {e}")))?;
    Ok(path)
}

/// Erstellt ein durchsuchbares PDF aus Bilddateien.
/// `pages`: Bilddateien (PNG/PNM/JPEG...), bereits gedreht/gefiltert.
pub fn create_pdf(pages: &[PathBuf], output: &Path, opts: &PdfOptions) -> Result<(), PdfError> {
    if pages.is_empty() {
        return Err(PdfError::NoPages);
    }
    if !tool_present("img2pdf") {
        return Err(PdfError::ToolMissing("img2pdf".into(), IMG2PDF_PKG.into()));
    }
    if opts.ocr_enabled && !tool_present("ocrmypdf") {
        return Err(PdfError::ToolMissing(
            "ocrmypdf".into(),
            OCRMYPDF_PKG.into(),
        ));
    }

    let tmp = std::env::temp_dir().join(format!(
        "papercrab-pdf-{}-{}",
        std::process::id(),
        chrono::Utc::now().timestamp_millis()
    ));
    std::fs::create_dir_all(&tmp)?;
    let raw_pdf = tmp.join("raw.pdf");

    // img2pdf
    let mut cmd = Command::new("img2pdf");
    cmd.arg("--output").arg(&raw_pdf);
    if let Some(title) = &opts.title {
        cmd.arg("--title").arg(title);
    }
    for p in pages {
        cmd.arg(p);
    }
    let out = cmd.output().map_err(PdfError::Io)?;
    if !out.status.success() {
        return Err(PdfError::Img2Pdf(
            String::from_utf8_lossy(&out.stderr).trim().to_string(),
        ));
    }

    // optional OCR
    if opts.ocr_enabled {
        let mut ocr = Command::new("ocrmypdf");
        ocr.arg("--language").arg(&opts.ocr_language);
        ocr.arg("--skip-text"); // schon durchsuchbare Seiten nicht neu OCR-en
        ocr.arg(&raw_pdf).arg(output);
        let out = ocr.output().map_err(PdfError::Io)?;
        if !out.status.success() {
            return Err(PdfError::OcrMyPdf(
                String::from_utf8_lossy(&out.stderr).trim().to_string(),
            ));
        }
    } else {
        std::fs::copy(&raw_pdf, output)?;
    }

    // aufräumen
    let _ = std::fs::remove_dir_all(&tmp);
    Ok(())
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
        crate::i18n::t(
            "No free file name in the consume folder.",
            "Kein freier Dateiname im Consume-Ordner.",
        )
        .into(),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn page_images_carry_their_resolution() {
        let dir = std::env::temp_dir().join(format!("papercrab-page-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();

        let mut bw = image::GrayImage::from_pixel(20, 10, image::Luma([255]));
        bw.put_pixel(3, 4, image::Luma([0]));
        let path = write_page_image(&DynamicImage::ImageLuma8(bw), 300, &dir.join("bw")).unwrap();
        assert_eq!(path.extension().unwrap(), "png");
        let reader =
            png::Decoder::new(std::io::BufReader::new(std::fs::File::open(&path).unwrap()))
                .read_info()
                .unwrap();
        let info = reader.info();
        assert_eq!(info.bit_depth, png::BitDepth::One);
        assert_eq!(info.pixel_dims.unwrap().xppu, 11811); // 300 dpi

        let gray = image::GrayImage::from_pixel(20, 10, image::Luma([128]));
        let path =
            write_page_image(&DynamicImage::ImageLuma8(gray), 300, &dir.join("gray")).unwrap();
        assert_eq!(path.extension().unwrap(), "jpg");
        let bytes = std::fs::read(&path).unwrap();
        // JFIF-Kopf: Einheit 1 (dpi), dann 300 als Big-Endian.
        let jfif = bytes.windows(5).position(|w| w == b"JFIF\0").unwrap();
        assert_eq!(&bytes[jfif + 7..jfif + 12], &[1, 1, 44, 1, 44]);

        // Ende-zu-Ende (nur wenn img2pdf installiert ist): A4 bei 300 dpi muss A4 bleiben.
        if tool_present("img2pdf") {
            let a4 = image::GrayImage::from_pixel(2480, 3508, image::Luma([200]));
            let page =
                write_page_image(&DynamicImage::ImageLuma8(a4), 300, &dir.join("a4")).unwrap();
            let out = dir.join("a4.pdf");
            create_pdf(&[page], &out, &PdfOptions::default()).unwrap();
            let pdf = String::from_utf8_lossy(&std::fs::read(&out).unwrap()).to_string();
            let media = pdf.split("/MediaBox").nth(1).expect("MediaBox");
            assert!(
                media.contains("595.2") && media.contains("841.92"),
                "{}",
                &media[..40]
            );
        }
        let _ = std::fs::remove_dir_all(dir);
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
