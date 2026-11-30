//! Einfache Leerseiten-Heuristik: zählt "Tinte" (dunkle Pixel) ohne den Rand.
//!
//! Echte Leerseiten aus dem Einzug sind nie reinweiß (Papierton, Rauschen, Schatten am Rand,
//! durchscheinende Rückseite). Deshalb zählt nur deutlich dunkle Fläche innerhalb des Rands.

use image::DynamicImage;

/// Pixel mit Helligkeit darunter gelten als Tinte (Durchscheinen liegt meist bei 180–220).
const INK_BELOW: u8 = 128;
/// Rand je Seite, der ignoriert wird (Schatten/Kanten vom Einzug).
const MARGIN_FRACTION: f64 = 0.05;
/// Weniger Tinte als dieser Anteil in Prozent = leer (eine Textzeile bei 300 dpi ≈ 0,14 %).
/// Einstellbar in den Einstellungen (`Config::blank_threshold_percent`).
pub const DEFAULT_THRESHOLD_PERCENT: f32 = 0.03;

/// Ob eine Seite mit diesem Tintenanteil (`ink_fraction`) bei dieser Schwelle als leer gilt.
pub fn is_blank(ink_fraction: f64, threshold_percent: f32) -> bool {
    ink_fraction * 100.0 < threshold_percent as f64
}

/// Anteil dunkler Pixel innerhalb des Rands, 0.0 bis 1.0.
pub fn ink_fraction(img: &DynamicImage) -> f64 {
    let luma = img.to_luma8();
    let (w, h) = luma.dimensions();
    let mx = (w as f64 * MARGIN_FRACTION) as u32;
    let my = (h as f64 * MARGIN_FRACTION) as u32;
    let mut total: u64 = 0;
    let mut ink: u64 = 0;
    for y in my..h.saturating_sub(my) {
        for x in mx..w.saturating_sub(mx) {
            total += 1;
            if luma.get_pixel(x, y).0[0] < INK_BELOW {
                ink += 1;
            }
        }
    }
    if total == 0 {
        0.0
    } else {
        ink as f64 / total as f64
    }
}

/// Splits a stack into documents at blank separator sheets. `blank` says for each page whether
/// it is blank; the result lists each document's page indices. A separator is a run of at
/// least `sides` blank pages (1 for single-sided scans, 2 for duplex, where a blank sheet has
/// two blank sides); its pages belong to no document. A shorter run (the empty back of a
/// single-sided letter in a duplex scan) stays in its document.
pub fn split_at_blank_sheets(blank: &[bool], sides: usize) -> Vec<Vec<usize>> {
    let mut documents = Vec::new();
    let mut current = Vec::new();
    let mut i = 0;
    while i < blank.len() {
        let run = blank[i..].iter().take_while(|&&b| b).count();
        if run >= sides.max(1) {
            if !current.is_empty() {
                documents.push(std::mem::take(&mut current));
            }
            i += run;
        } else {
            current.push(i);
            i += 1;
        }
    }
    if !current.is_empty() {
        documents.push(current);
    }
    documents
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{Luma, Rgba, RgbaImage};

    fn is_blank(img: &DynamicImage) -> bool {
        super::is_blank(ink_fraction(img), DEFAULT_THRESHOLD_PERCENT)
    }

    fn page(fill: u8) -> image::GrayImage {
        image::GrayImage::from_pixel(400, 560, Luma([fill]))
    }

    #[test]
    fn stacks_split_at_blank_sheets() {
        let (t, f) = (true, false);
        // Single-sided: every blank page separates.
        assert_eq!(
            split_at_blank_sheets(&[f, f, t, f, t, t, f], 1),
            vec![vec![0, 1], vec![3], vec![6]]
        );
        // Duplex: a single blank side stays, a blank sheet (both sides) separates.
        assert_eq!(
            split_at_blank_sheets(&[f, t, f, f, t, t, f, f], 2),
            vec![vec![0, 1, 2, 3], vec![6, 7]]
        );
        // A blank back followed by a separator sheet: all three go.
        assert_eq!(
            split_at_blank_sheets(&[f, t, t, t, f], 2),
            vec![vec![0], vec![4]]
        );
        // Separators at the ends make no empty documents.
        assert_eq!(split_at_blank_sheets(&[t, f, t], 1), vec![vec![1]]);
        assert!(split_at_blank_sheets(&[t, t], 1).is_empty());
        assert_eq!(split_at_blank_sheets(&[f, f], 1), vec![vec![0, 1]]);
    }

    #[test]
    fn white_page_is_blank() {
        let img =
            DynamicImage::ImageRgba8(RgbaImage::from_pixel(10, 10, Rgba([255, 255, 255, 255])));
        assert!(is_blank(&img));
    }

    #[test]
    fn greyish_paper_with_dark_edges_and_dust_is_blank() {
        let mut img = page(232);
        for y in 0..560 {
            for x in 0..8 {
                img.put_pixel(x, y, Luma([20])); // Einzugsschatten am Rand
            }
        }
        img.put_pixel(200, 300, Luma([0])); // Staubkorn
        img.put_pixel(201, 300, Luma([0]));
        assert!(is_blank(&DynamicImage::ImageLuma8(img)));
    }

    #[test]
    fn single_text_line_is_not_blank() {
        let mut img = page(240);
        // Textzeile: 300 px breit, 8 px hoch, jede zweite Spalte Tinte.
        for y in 100..108 {
            for x in (50..350).step_by(2) {
                img.put_pixel(x, y, Luma([30]));
            }
        }
        let img = DynamicImage::ImageLuma8(img);
        assert!(!is_blank(&img));
        // A less sensitive setting lets it pass as blank.
        assert!(super::is_blank(ink_fraction(&img), 1.0));
    }
}
