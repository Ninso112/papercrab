//! Tidying scanned pages: straightening (deskew), trimming the dark border a scanner leaves
//! beside the sheet, and brightness/contrast.

use image::{DynamicImage, GenericImageView, GrayImage, Rgb, RgbImage};

/// Larger skews are not corrected: a page that far off is more likely meant that way
/// (or not text), and the search stays cheap.
const MAX_SKEW_DEGREES: f32 = 6.0;
/// Below this the page counts as straight.
const MIN_SKEW_DEGREES: f32 = 0.15;
/// The skew is measured on a copy this large at most.
const SKEW_SAMPLE_SIDE: u32 = 700;
/// Pixels darker than this are the scanner's background beside the sheet.
const BORDER_BELOW: u8 = 60;
/// A row or column is border when this share of it is that dark.
const BORDER_SHARE: f64 = 0.9;
/// At most this share of the page is trimmed from one side.
const MAX_TRIM: f64 = 0.25;

/// What to do with a page right after it was scanned.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Tidy {
    pub straighten: bool,
    pub trim_borders: bool,
}

impl Tidy {
    pub fn apply(self, image: DynamicImage) -> DynamicImage {
        let image = if self.trim_borders {
            trim_dark_borders(image)
        } else {
            image
        };
        if self.straighten {
            straighten(image)
        } else {
            image
        }
    }
}

/// The angle in degrees the page's text lines are tilted by (positive: clockwise on screen),
/// or 0.0 when the page is straight or has too little on it to tell.
///
/// Projection profile: for each candidate angle the ink pixels are counted per row of the
/// page as it would look turned back by that angle. Text lines that run along the rows give
/// a profile with sharp peaks, which the sum of squares rewards.
pub fn skew_degrees(image: &DynamicImage) -> f32 {
    let small = image
        .thumbnail(SKEW_SAMPLE_SIDE, SKEW_SAMPLE_SIDE)
        .to_luma8();
    let (w, h) = small.dimensions();
    let mean = small.pixels().map(|p| p.0[0] as u64).sum::<u64>() / (w as u64 * h as u64).max(1);
    let ink_below = (mean as i64 - 50).clamp(40, 150) as u8;
    let (cx, cy) = (w as f32 / 2.0, h as f32 / 2.0);
    let ink: Vec<(f32, f32)> = small
        .enumerate_pixels()
        .filter(|(_, _, p)| p.0[0] < ink_below)
        .map(|(x, y, _)| (x as f32 - cx, y as f32 - cy))
        .collect();
    // Too little ink to see lines in, or so much that it is a photo or a dark page.
    let share = ink.len() as f64 / (w as f64 * h as f64).max(1.0);
    if ink.len() < 150 || share > 0.5 {
        return 0.0;
    }

    let rows = (w + h) as usize;
    let score = |degrees: f32| -> f64 {
        let (sin, cos) = degrees.to_radians().sin_cos();
        let mut profile = vec![0u32; rows];
        for &(x, y) in &ink {
            // The row this pixel lands in when the page is turned back by `degrees`.
            let row = y * cos - x * sin + rows as f32 / 2.0;
            if let Some(count) = profile.get_mut(row as usize) {
                *count += 1;
            }
        }
        profile.iter().map(|&c| (c as f64) * (c as f64)).sum()
    };

    let best_of = |from: f32, to: f32, step: f32| {
        let steps = ((to - from) / step).round() as i32;
        (0..=steps)
            .map(|i| from + i as f32 * step)
            .map(|a| (a, score(a)))
            .fold(
                (0.0, f64::MIN),
                |best, c| if c.1 > best.1 { c } else { best },
            )
    };
    let (coarse, _) = best_of(-MAX_SKEW_DEGREES, MAX_SKEW_DEGREES, 0.5);
    let (angle, best) = best_of(coarse - 0.5, coarse + 0.5, 0.1);
    // Only when the tilted reading is clearly better than the straight one.
    if angle.abs() < MIN_SKEW_DEGREES || best < score(0.0) * 1.05 {
        0.0
    } else {
        angle
    }
}

/// Turns the page so its text lines run level. Returns it unchanged when it is straight.
pub fn straighten(image: DynamicImage) -> DynamicImage {
    let skew = skew_degrees(&image);
    if skew == 0.0 {
        image
    } else {
        rotate(&image, -skew)
    }
}

/// Rotates around the centre by `degrees` (positive: clockwise on screen), keeping the size.
/// What turns in from outside is white, like paper.
pub fn rotate(image: &DynamicImage, degrees: f32) -> DynamicImage {
    let (w, h) = image.dimensions();
    let (sin, cos) = degrees.to_radians().sin_cos();
    let (cx, cy) = ((w as f32 - 1.0) / 2.0, (h as f32 - 1.0) / 2.0);
    // For each pixel of the result, where it comes from in the source.
    let source = |x: u32, y: u32| {
        let (dx, dy) = (x as f32 - cx, y as f32 - cy);
        (cx + dx * cos + dy * sin, cy - dx * sin + dy * cos)
    };
    // Bilinear: the four pixels around the source point, weighted by how close they are.
    let sample = |sx: f32, sy: f32, at: &dyn Fn(u32, u32) -> f32| -> f32 {
        if sx < 0.0 || sy < 0.0 || sx > w as f32 - 1.0 || sy > h as f32 - 1.0 {
            return 255.0;
        }
        let (x0, y0) = (sx.floor() as u32, sy.floor() as u32);
        let (x1, y1) = ((x0 + 1).min(w - 1), (y0 + 1).min(h - 1));
        let (fx, fy) = (sx - x0 as f32, sy - y0 as f32);
        let top = at(x0, y0) * (1.0 - fx) + at(x1, y0) * fx;
        let bottom = at(x0, y1) * (1.0 - fx) + at(x1, y1) * fx;
        top * (1.0 - fy) + bottom * fy
    };
    match image {
        DynamicImage::ImageLuma8(gray) => {
            let at = |x, y| gray.get_pixel(x, y).0[0] as f32;
            DynamicImage::ImageLuma8(GrayImage::from_fn(w, h, |x, y| {
                let (sx, sy) = source(x, y);
                image::Luma([sample(sx, sy, &at).round() as u8])
            }))
        }
        other => {
            let rgb = other.to_rgb8();
            DynamicImage::ImageRgb8(RgbImage::from_fn(w, h, |x, y| {
                let (sx, sy) = source(x, y);
                let channel = |c: usize| {
                    let at = |x, y| rgb.get_pixel(x, y).0[c] as f32;
                    sample(sx, sy, &at).round() as u8
                };
                Rgb([channel(0), channel(1), channel(2)])
            }))
        }
    }
}

/// Cuts off the dark border a scanner leaves where no paper was (a sheet narrower than the
/// feeder, a black lid). Only rows and columns that are dark almost all the way are cut, so
/// dark content on the page stays.
pub fn trim_dark_borders(image: DynamicImage) -> DynamicImage {
    let luma = image.to_luma8();
    let (w, h) = luma.dimensions();
    if w < 8 || h < 8 {
        return image;
    }
    // Every few pixels is enough to tell a border.
    let step_x = (w / 400).max(1) as usize;
    let step_y = (h / 400).max(1) as usize;
    let dark_row = |y: u32| {
        let dark = (0..w)
            .step_by(step_x)
            .filter(|&x| luma.get_pixel(x, y).0[0] < BORDER_BELOW)
            .count();
        dark as f64 >= (w as usize).div_ceil(step_x) as f64 * BORDER_SHARE
    };
    let dark_column = |x: u32| {
        let dark = (0..h)
            .step_by(step_y)
            .filter(|&y| luma.get_pixel(x, y).0[0] < BORDER_BELOW)
            .count();
        dark as f64 >= (h as usize).div_ceil(step_y) as f64 * BORDER_SHARE
    };
    let (max_x, max_y) = ((w as f64 * MAX_TRIM) as u32, (h as f64 * MAX_TRIM) as u32);
    let top = (0..max_y).take_while(|&y| dark_row(y)).count() as u32;
    let bottom = (0..max_y).take_while(|&i| dark_row(h - 1 - i)).count() as u32;
    let left = (0..max_x).take_while(|&x| dark_column(x)).count() as u32;
    let right = (0..max_x).take_while(|&i| dark_column(w - 1 - i)).count() as u32;
    if top + bottom + left + right == 0 {
        return image;
    }
    image.crop_imm(left, top, w - left - right, h - top - bottom)
}

/// Cuts the page down to a frame given as fractions of its width and height
/// (`[left, top, right, bottom]`, each 0.0 to 1.0, in any order). `None` for a frame too
/// small to be meant.
pub fn crop_to(image: &DynamicImage, frame: [f32; 4]) -> Option<DynamicImage> {
    let (w, h) = image.dimensions();
    let along = |a: f32, b: f32, size: u32| {
        let (from, to) = (a.min(b).clamp(0.0, 1.0), a.max(b).clamp(0.0, 1.0));
        let start = (from * size as f32).round() as u32;
        let end = (to * size as f32).round() as u32;
        (start, end.saturating_sub(start))
    };
    let (x, width) = along(frame[0], frame[2], w);
    let (y, height) = along(frame[1], frame[3], h);
    (width >= 16 && height >= 16).then(|| image.crop_imm(x, y, width, height))
}

/// Brightness and contrast, each from -100 to 100; 0 leaves the page as scanned.
pub fn adjust(image: &DynamicImage, brightness: i32, contrast: i32) -> DynamicImage {
    let mut out = image.clone();
    if brightness != 0 {
        out = out.brighten(brightness);
    }
    if contrast != 0 {
        out = out.adjust_contrast(contrast as f32);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Luma;

    /// A page with lines of "text": dashes, so there is structure along the lines too.
    fn text_page() -> DynamicImage {
        let mut img = GrayImage::from_pixel(600, 800, Luma([245]));
        for line in 0..30 {
            let y0 = 80 + line * 22;
            for y in y0..y0 + 7 {
                for x in 60..540 {
                    if (x / 9) % 4 != 3 {
                        img.put_pixel(x, y, Luma([25]));
                    }
                }
            }
        }
        DynamicImage::ImageLuma8(img)
    }

    #[test]
    fn a_straight_page_is_left_alone() {
        let page = text_page();
        assert_eq!(skew_degrees(&page), 0.0);
        assert_eq!(straighten(page.clone()).to_luma8(), page.to_luma8());
    }

    #[test]
    fn a_tilted_page_is_measured_and_straightened() {
        for tilt in [2.4_f32, -3.2, 0.8] {
            let tilted = rotate(&text_page(), tilt);
            let measured = skew_degrees(&tilted);
            assert!(
                (measured - tilt).abs() < 0.25,
                "tilt {tilt}, measured {measured}"
            );
            let fixed = straighten(tilted);
            assert_eq!(skew_degrees(&fixed), 0.0, "tilt {tilt}");
        }
    }

    #[test]
    fn empty_and_dark_pages_are_not_turned() {
        let white = DynamicImage::ImageLuma8(GrayImage::from_pixel(300, 400, Luma([250])));
        assert_eq!(skew_degrees(&white), 0.0);
        let black = DynamicImage::ImageLuma8(GrayImage::from_pixel(300, 400, Luma([5])));
        assert_eq!(skew_degrees(&black), 0.0);
    }

    #[test]
    fn rotating_keeps_size_and_colour() {
        let rgb = RgbImage::from_pixel(40, 30, Rgb([200, 30, 30]));
        let turned = rotate(&DynamicImage::ImageRgb8(rgb), 3.0);
        assert_eq!(turned.dimensions(), (40, 30));
        assert_eq!(turned.to_rgb8().get_pixel(20, 15).0, [200, 30, 30]);
        // The corner turned in from outside is white.
        assert_eq!(turned.to_rgb8().get_pixel(39, 0).0, [255, 255, 255]);
    }

    #[test]
    fn dark_borders_are_trimmed_but_dark_content_stays() {
        let mut img = GrayImage::from_pixel(400, 500, Luma([10]));
        // The sheet: light, with a black bar across most of its width on it.
        for y in 40..470 {
            for x in 30..360 {
                img.put_pixel(x, y, Luma([240]));
            }
        }
        for y in 200..230 {
            for x in 60..330 {
                img.put_pixel(x, y, Luma([0]));
            }
        }
        let trimmed = trim_dark_borders(DynamicImage::ImageLuma8(img));
        assert_eq!(trimmed.dimensions(), (330, 430));
        assert_eq!(trimmed.to_luma8().get_pixel(0, 0).0[0], 240);

        let clean = DynamicImage::ImageLuma8(GrayImage::from_pixel(100, 100, Luma([240])));
        assert_eq!(trim_dark_borders(clean).dimensions(), (100, 100));
        // An all-dark page is not trimmed away: at most a quarter from each side.
        let dark = DynamicImage::ImageLuma8(GrayImage::from_pixel(100, 100, Luma([0])));
        assert_eq!(trim_dark_borders(dark).dimensions(), (50, 50));
    }

    #[test]
    fn a_page_is_cut_down_to_a_frame() {
        let mut img = GrayImage::from_pixel(200, 400, Luma([255]));
        img.put_pixel(50, 100, Luma([0]));
        let page = DynamicImage::ImageLuma8(img);
        let cut = crop_to(&page, [0.25, 0.25, 0.75, 0.5]).unwrap();
        assert_eq!(cut.dimensions(), (100, 100));
        assert_eq!(cut.to_luma8().get_pixel(0, 0).0[0], 0);
        // Dragged from the bottom right, or past the edge: the same frame, kept on the page.
        let reversed = crop_to(&page, [0.75, 0.5, 0.25, 0.25]).unwrap();
        assert_eq!(reversed.dimensions(), (100, 100));
        assert_eq!(
            crop_to(&page, [-0.5, 0.0, 0.5, 2.0]).unwrap().dimensions(),
            (100, 400)
        );
        // A click without a drag is no frame.
        assert!(crop_to(&page, [0.5, 0.5, 0.51, 0.51]).is_none());
    }

    #[test]
    fn brightness_and_contrast_change_the_page() {
        let gray = DynamicImage::ImageLuma8(GrayImage::from_pixel(4, 4, Luma([100])));
        assert_eq!(adjust(&gray, 0, 0).to_luma8(), gray.to_luma8());
        assert_eq!(adjust(&gray, 40, 0).to_luma8().get_pixel(0, 0).0[0], 140);
        assert!(adjust(&gray, 0, 50).to_luma8().get_pixel(0, 0).0[0] < 100);
    }
}
