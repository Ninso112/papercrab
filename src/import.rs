//! Adding pages from files: images as they are, PDFs page by page through `pdftoppm`
//! (poppler), the way scanning goes through `scanimage`.

use std::path::{Path, PathBuf};

use crate::scanner::blank::ink_fraction;
use crate::scanner::scan::{make_temp_dir, ScannedPage};

/// File extensions `load` reads, for the file dialog.
pub const EXTENSIONS: &[&str] = &["png", "jpg", "jpeg", "tif", "tiff", "bmp", "pnm", "pdf"];

fn is_pdf(path: &Path) -> bool {
    path.extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("pdf"))
}

/// Loads the files as pages, in the order given. `dpi` is the resolution images are taken to
/// have (files rarely say) and the one PDF pages are drawn at. What couldn't be read is
/// listed by name in the second result.
pub fn load(paths: &[PathBuf], dpi: u32) -> (Vec<ScannedPage>, Vec<String>) {
    let mut pages = Vec::new();
    let mut failed = Vec::new();
    let mut add = |image: image::DynamicImage| {
        let ink = ink_fraction(&image);
        pages.push(ScannedPage { image, ink, dpi });
    };
    for path in paths {
        let name = path
            .file_name()
            .unwrap_or(path.as_os_str())
            .to_string_lossy()
            .into_owned();
        if is_pdf(path) {
            match pdf_pages(path, dpi) {
                Ok(images) => images.into_iter().for_each(&mut add),
                Err(error) => failed.push(format!("{name}: {error}")),
            }
        } else {
            match image::open(path) {
                Ok(image) => add(image),
                Err(error) => failed.push(format!("{name}: {error}")),
            }
        }
    }
    (pages, failed)
}

/// The pages of a PDF as images, drawn by `pdftoppm`.
fn pdf_pages(pdf: &Path, dpi: u32) -> Result<Vec<image::DynamicImage>, String> {
    let dir = make_temp_dir().map_err(|e| e.to_string())?;
    let result = (|| {
        let out = crate::command("pdftoppm")
            .args(["-r", &dpi.to_string(), "-png"])
            .arg(pdf)
            .arg(dir.join("page"))
            .output()
            .map_err(|e| match e.kind() {
                std::io::ErrorKind::NotFound => crate::i18n::t(
                    "Adding PDFs needs pdftoppm (package poppler or poppler-utils).",
                    "Zum Hinzufügen von PDFs wird pdftoppm gebraucht (Paket poppler oder poppler-utils).",
                )
                .to_string(),
                _ => e.to_string(),
            })?;
        if !out.status.success() {
            return Err(String::from_utf8_lossy(&out.stderr).trim().to_string());
        }
        // pdftoppm names them page-1.png, or page-01.png with as many digits as the last needs.
        let number = |p: &PathBuf| {
            p.file_stem()
                .and_then(|s| s.to_str())
                .and_then(|s| s.rsplit('-').next())
                .and_then(|n| n.parse::<u32>().ok())
        };
        let mut files: Vec<PathBuf> = std::fs::read_dir(&dir)
            .map_err(|e| e.to_string())?
            .flatten()
            .map(|e| e.path())
            .filter(|p| number(p).is_some())
            .collect();
        files.sort_by_key(number);
        files
            .iter()
            .map(|f| image::open(f).map_err(|e| e.to_string()))
            .collect()
    })();
    let _ = std::fs::remove_dir_all(&dir);
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn images_load_in_order_and_failures_are_named() {
        let dir = make_temp_dir().unwrap();
        let white = dir.join("a.png");
        let black = dir.join("b.png");
        image::GrayImage::from_pixel(40, 60, image::Luma([255]))
            .save(&white)
            .unwrap();
        image::GrayImage::from_pixel(40, 60, image::Luma([0]))
            .save(&black)
            .unwrap();
        let broken = dir.join("broken.jpg");
        std::fs::write(&broken, b"not an image").unwrap();

        let (pages, failed) = load(&[black, broken, white], 200);
        assert_eq!(pages.len(), 2);
        assert!(pages[0].ink > 0.9 && pages[1].ink == 0.0);
        assert_eq!(pages[0].dpi, 200);
        assert_eq!(failed.len(), 1);
        assert!(failed[0].starts_with("broken.jpg: "));
        let _ = std::fs::remove_dir_all(dir);
    }

    /// A PDF Papercrab wrote comes back as the same pages (needs pdftoppm; skipped without).
    #[test]
    fn pdf_pages_come_back_at_the_asked_resolution() {
        if !crate::pdf::tool_present("pdftoppm") {
            return;
        }
        let dir = make_temp_dir().unwrap();
        let pdf = dir.join("two.pdf");
        let page = |v| {
            (
                image::DynamicImage::ImageLuma8(image::GrayImage::from_pixel(
                    100,
                    150,
                    image::Luma([v]),
                )),
                100,
            )
        };
        crate::pdf::create_pdf(&[page(255), page(0)], &pdf, &Default::default()).unwrap();
        let (pages, failed) = load(&[pdf], 100);
        assert!(failed.is_empty(), "{failed:?}");
        assert_eq!(pages.len(), 2);
        assert_eq!(
            (pages[0].image.width(), pages[0].image.height()),
            (100, 150)
        );
        assert!(pages[0].ink == 0.0 && pages[1].ink > 0.9);
        let _ = std::fs::remove_dir_all(dir);
    }
}
