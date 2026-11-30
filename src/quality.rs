//! Checks a scanned page for what makes a scan worth repeating: blurred, too dark, text cut
//! off at the edge, or, in a stack from the feeder, a page of another length than the rest
//! (two sheets pulled in at once, or one folded or pulled in skewed).

use image::{DynamicImage, GrayImage};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Issue {
    Blurry,
    Dark,
    CutOff,
    LengthDiffers,
}

impl Issue {
    pub fn describe(self) -> &'static str {
        use crate::i18n::t;
        match self {
            Issue::Blurry => t("Looks blurred"),
            Issue::Dark => t("Looks too dark"),
            Issue::CutOff => t("Text runs into the edge: maybe cut off"),
            Issue::LengthDiffers => t(
                "Another length than the other pages: two sheets at once, or a folded or skewed sheet?",
            ),
        }
    }
}

/// Pages are looked at with this many pixels per millimetre, so the limits below hold at
/// any resolution.
const PX_PER_MM: f32 = 4.0;
/// Sharp text has sharp edges: below this the page counts as blurred.
const MIN_SHARPNESS: f64 = 1500.0;
/// The paper's brightness (the most common one) below this is too dark.
const MIN_PAPER: u8 = 145;
/// A dark pixel, for the cut-off check.
const INK_BELOW: u8 = 110;

fn sample(image: &DynamicImage, dpi: u32) -> GrayImage {
    let scale = PX_PER_MM / (dpi.max(1) as f32 / 25.4);
    let (w, h) = (image.width(), image.height());
    let (sw, sh) = (
        ((w as f32 * scale).round() as u32).clamp(1, w),
        ((h as f32 * scale).round() as u32).clamp(1, h),
    );
    image
        .resize_exact(sw, sh, image::imageops::FilterType::Triangle)
        .to_luma8()
}

/// How sharp the edges on the page are: the spread of the Laplacian over the pixels where
/// something changes (text, lines). Blur flattens it.
pub fn sharpness(gray: &GrayImage) -> f64 {
    let (w, h) = gray.dimensions();
    if w < 3 || h < 3 {
        return 0.0;
    }
    let at = |x: u32, y: u32| gray.get_pixel(x, y).0[0] as f64;
    let mut values = Vec::new();
    for y in 1..h - 1 {
        for x in 1..w - 1 {
            let laplacian =
                at(x - 1, y) + at(x + 1, y) + at(x, y - 1) + at(x, y + 1) - 4.0 * at(x, y);
            // Only where there is something: paper and its grain would water it down.
            if laplacian.abs() > 8.0 {
                values.push(laplacian);
            }
        }
    }
    if values.len() < 200 {
        return f64::MAX; // too little on the page to judge
    }
    let mean = values.iter().sum::<f64>() / values.len() as f64;
    values.iter().map(|v| (v - mean).powi(2)).sum::<f64>() / values.len() as f64
}

/// The most common brightness: the paper's.
fn paper(gray: &GrayImage) -> u8 {
    let mut histogram = [0u32; 256];
    for p in gray.pixels() {
        histogram[p.0[0] as usize] += 1;
    }
    (0..256).max_by_key(|&v| histogram[v]).unwrap_or(255) as u8
}

/// Whether text runs into the top or bottom edge: the outermost rows have some ink across
/// the middle of the page, as cut lines of text do (a scanner's shadow is dark all along).
fn cut_off(gray: &GrayImage) -> bool {
    let (w, h) = gray.dimensions();
    if w < 20 || h < 20 {
        return false;
    }
    let (left, right) = (w / 20, w - w / 20);
    let partly_inked = |y: u32| {
        let ink = (left..right)
            .filter(|&x| gray.get_pixel(x, y).0[0] < INK_BELOW)
            .count() as f64
            / (right - left) as f64;
        (0.02..0.6).contains(&ink)
    };
    let band = 3u32; // the outermost 3 px: under a millimetre
    let at_top = (0..band).filter(|&y| partly_inked(y)).count();
    let at_bottom = (h - band..h).filter(|&y| partly_inked(y)).count();
    at_top >= 2 || at_bottom >= 2
}

/// What is wrong with a page on its own. Blank pages are not checked for sharpness.
pub fn check(image: &DynamicImage, dpi: u32, blank: bool) -> Vec<Issue> {
    let gray = sample(image, dpi);
    let mut issues = Vec::new();
    if !blank && sharpness(&gray) < MIN_SHARPNESS {
        issues.push(Issue::Blurry);
    }
    if paper(&gray) < MIN_PAPER {
        issues.push(Issue::Dark);
    }
    if !blank && cut_off(&gray) {
        issues.push(Issue::CutOff);
    }
    issues
}

/// Which pages of a stack from the feeder have another length than most: more than 6 % off
/// the middle one. Fewer than three pages give nothing to compare.
pub fn length_outliers(heights: &[u32]) -> Vec<bool> {
    if heights.len() < 3 {
        return vec![false; heights.len()];
    }
    let mut sorted = heights.to_vec();
    sorted.sort_unstable();
    let median = sorted[sorted.len() / 2] as f64;
    heights
        .iter()
        .map(|&h| (h as f64 - median).abs() > median * 0.06)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Luma;

    fn letter() -> DynamicImage {
        image::open(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/fixtures/letter_de.png"
        ))
        .unwrap()
    }

    #[test]
    fn sharpness_of_sharp_and_blurred_pages() {
        // The letter's upper part, with its heading and lines of text: blurring a whole page
        // several times takes a while in a test build.
        let page = letter().crop_imm(0, 380, 1240, 420);
        for (sigma, expect_blurry) in [(0.0, false), (0.6, false), (2.0, true), (3.5, true)] {
            let image = if sigma > 0.0 {
                page.blur(sigma)
            } else {
                page.clone()
            };
            let value = sharpness(&sample(&image, 150));
            println!("sigma {sigma}: sharpness {value:.0}");
            let blurry = check(&image, 150, false).contains(&Issue::Blurry);
            assert_eq!(blurry, expect_blurry, "sigma {sigma}: sharpness {value:.0}");
        }
        // At another resolution the same page judges the same.
        // (The upper part only: blurring a whole page at 300 dpi takes a while.)
        let large =
            page.crop_imm(0, 0, 620, 420)
                .resize(1240, 840, image::imageops::FilterType::Lanczos3);
        assert!(!check(&large, 300, false).contains(&Issue::Blurry));
        assert!(check(&large.blur(4.0), 300, false).contains(&Issue::Blurry));
        // A blank page is never blurred.
        let white = DynamicImage::ImageLuma8(GrayImage::from_pixel(600, 800, Luma([245])));
        assert!(check(&white, 150, true).is_empty());
    }

    #[test]
    fn dark_paper_is_reported() {
        let page = letter();
        assert!(!check(&page, 150, false).contains(&Issue::Dark));
        assert!(check(&page.brighten(-130), 150, false).contains(&Issue::Dark));
    }

    #[test]
    fn text_running_into_the_edge_is_reported() {
        let page = letter().to_luma8();
        assert!(
            !check(&DynamicImage::ImageLuma8(page.clone()), 150, false).contains(&Issue::CutOff)
        );
        // The bottom half: the cut goes through the lines of the amounts.
        let (w, h) = page.dimensions();
        let cut = image::imageops::crop_imm(&page, 0, 0, w, h * 2 / 5 + 7).to_image();
        let found = check(&DynamicImage::ImageLuma8(cut), 150, false);
        assert!(found.contains(&Issue::CutOff), "{found:?}");
        // A scanner's shadow along the edge is no text.
        let mut shadow = page.clone();
        for y in h - 4..h {
            for x in 0..w {
                shadow.put_pixel(x, y, Luma([15]));
            }
        }
        assert!(!check(&DynamicImage::ImageLuma8(shadow), 150, false).contains(&Issue::CutOff));
    }

    #[test]
    fn a_page_of_another_length_stands_out() {
        assert_eq!(
            length_outliers(&[3508, 3512, 6900, 3505, 3150]),
            vec![false, false, true, false, true]
        );
        assert_eq!(length_outliers(&[3508, 6900]), vec![false, false]);
        assert!(length_outliers(&[3508, 3500, 3520]).iter().all(|o| !o));
    }
}
