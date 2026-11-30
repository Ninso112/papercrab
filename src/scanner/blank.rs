//! Einfache Leerseiten-Heuristik: zählt "Tinte" (dunkle Pixel) ohne den Rand.
//!
//! Echte Leerseiten aus dem Einzug sind nie reinweiß (Papierton, Rauschen, Schatten am Rand,
//! durchscheinende Rückseite). Deshalb zählt nur deutlich dunkle Fläche innerhalb des Rands.

use image::DynamicImage;

/// ponytail: feste Schwellen; bei Fehlerkennung hier nachjustieren (ggf. später in die Config).
/// Pixel mit Helligkeit darunter gelten als Tinte (Durchscheinen liegt meist bei 180–220).
const INK_BELOW: u8 = 128;
/// Rand je Seite, der ignoriert wird (Schatten/Kanten vom Einzug).
const MARGIN_FRACTION: f64 = 0.05;
/// Weniger Tinte als dieser Anteil = leer (eine Textzeile bei 300 dpi ≈ 0,14 %).
const MAX_INK_FRACTION: f64 = 0.0003;

/// Prüft, ob ein Bild eine Leerseite ist.
pub fn is_blank(img: &DynamicImage) -> bool {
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
    total == 0 || (ink as f64 / total as f64) < MAX_INK_FRACTION
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{Luma, Rgba, RgbaImage};

    fn page(fill: u8) -> image::GrayImage {
        image::GrayImage::from_pixel(400, 560, Luma([fill]))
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
        assert!(!is_blank(&DynamicImage::ImageLuma8(img)));
    }
}
