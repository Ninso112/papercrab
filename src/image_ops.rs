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

/// Items lying apart on the scanner's glass (receipts, cards, photos), each as
/// `[x, y, width, height]` in the page's pixels, top to bottom and left to right. A page with
/// one item, or none, gives one frame or none.
///
/// The page is looked at one pixel per millimetre and cut along empty bands at least
/// `ITEM_GAP_MM` wide, across and down in turn (an XY cut), until nothing more comes apart.
pub fn items_on_glass(image: &DynamicImage, dpi: u32) -> Vec<[u32; 4]> {
    /// Items have to lie at least this far apart, or they count as one.
    const ITEM_GAP_MM: usize = 10;
    /// Smaller than this on a side is dust, not an item.
    const MIN_ITEM_MM: usize = 15;
    /// Room kept around an item.
    const MARGIN_MM: f32 = 3.0;

    let (w, h) = image.dimensions();
    let per_mm = dpi.max(1) as f32 / 25.4;
    let (sw, sh) = (
        ((w as f32 / per_mm).round() as u32).max(1),
        ((h as f32 / per_mm).round() as u32).max(1),
    );
    let small = image
        .resize_exact(sw, sh, image::imageops::FilterType::Triangle)
        .to_luma8();
    // The glass's background is the most common brightness: the lid, white or black.
    let mut histogram = [0u32; 256];
    for p in small.pixels() {
        histogram[p.0[0] as usize] += 1;
    }
    let background = (0..256).max_by_key(|&v| histogram[v]).unwrap_or(255) as i32;
    let content: Vec<bool> = small
        .pixels()
        .map(|p| (p.0[0] as i32 - background).abs() > 28)
        .collect();
    let at = |x: usize, y: usize| content[y * sw as usize + x];

    // The runs of rows (or columns) of a region that have content, split at empty bands.
    let runs = |x0: usize, y0: usize, x1: usize, y1: usize, rows: bool| -> Vec<(usize, usize)> {
        let (len, across) = if rows {
            (y1 - y0, x1 - x0)
        } else {
            (x1 - x0, y1 - y0)
        };
        // A stray dark pixel or two don't make a line of content.
        let needed = (across / 250).max(1);
        let filled: Vec<bool> = (0..len)
            .map(|i| {
                let count = (0..across)
                    .filter(|&j| {
                        if rows {
                            at(x0 + j, y0 + i)
                        } else {
                            at(x0 + i, y0 + j)
                        }
                    })
                    .count();
                count > needed
            })
            .collect();
        let mut out: Vec<(usize, usize)> = Vec::new();
        let mut i = 0;
        while i < len {
            if !filled[i] {
                i += 1;
                continue;
            }
            let start = i;
            let mut end = i + 1;
            let mut gap = 0;
            let mut j = i + 1;
            while j < len && gap < ITEM_GAP_MM {
                if filled[j] {
                    end = j + 1;
                    gap = 0;
                } else {
                    gap += 1;
                }
                j += 1;
            }
            out.push((start, end));
            i = j;
        }
        out
    };

    let mut found: Vec<[usize; 4]> = Vec::new();
    // (region, cut along rows next?, tries without a cut)
    let mut todo = vec![([0usize, 0, sw as usize, sh as usize], true, 0u8)];
    while let Some(([x0, y0, x1, y1], rows, idle)) = todo.pop() {
        let parts = runs(x0, y0, x1, y1, rows);
        match parts.len() {
            0 => {}
            // Nothing to cut this way: try the other, and stop when neither cuts.
            1 => {
                let (a, b) = parts[0];
                let region = if rows {
                    [x0, y0 + a, x1, y0 + b]
                } else {
                    [x0 + a, y0, x0 + b, y1]
                };
                if idle >= 1 {
                    found.push(region);
                } else {
                    todo.push((region, !rows, idle + 1));
                }
            }
            _ => {
                for (a, b) in parts {
                    let region = if rows {
                        [x0, y0 + a, x1, y0 + b]
                    } else {
                        [x0 + a, y0, x0 + b, y1]
                    };
                    todo.push((region, !rows, 0));
                }
            }
        }
    }
    found.retain(|r| r[2] - r[0] >= MIN_ITEM_MM && r[3] - r[1] >= MIN_ITEM_MM);
    found.sort_by_key(|r| (r[1] / (ITEM_GAP_MM * 2), r[0]));
    found
        .into_iter()
        .map(|[x0, y0, x1, y1]| {
            // Back to the page's pixels, with a little room around.
            let left = ((x0 as f32 - MARGIN_MM) * per_mm).max(0.0) as u32;
            let top = ((y0 as f32 - MARGIN_MM) * per_mm).max(0.0) as u32;
            let right = (((x1 as f32 + MARGIN_MM) * per_mm) as u32).min(w);
            let bottom = (((y1 as f32 + MARGIN_MM) * per_mm) as u32).min(h);
            [left, top, right - left, bottom - top]
        })
        .collect()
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

    /// A sheet of paper slightly darker than the lid, with lines of text, at (x, y) in mm.
    fn put_receipt(img: &mut GrayImage, x: u32, y: u32, w: u32, h: u32, per_mm: u32) {
        for py in y * per_mm..(y + h) * per_mm {
            for px in x * per_mm..(x + w) * per_mm {
                let mm_y = (py / per_mm) - y;
                let text = mm_y % 6 == 2 && px > (x + 4) * per_mm && px < (x + w - 4) * per_mm;
                img.put_pixel(px, py, Luma([if text { 40 } else { 215 }]));
            }
        }
    }

    #[test]
    fn items_on_the_glass_are_told_apart() {
        // 4 px per mm is about 100 dpi; the lid is white.
        let (per_mm, dpi) = (4, 102);
        let mut glass = GrayImage::from_pixel(210 * per_mm, 297 * per_mm, Luma([250]));
        put_receipt(&mut glass, 15, 20, 70, 110, per_mm); // top left
        put_receipt(&mut glass, 115, 30, 60, 60, per_mm); // top right
        put_receipt(&mut glass, 40, 170, 120, 80, per_mm); // below, across
        let items = items_on_glass(&DynamicImage::ImageLuma8(glass), dpi);
        assert_eq!(items.len(), 3, "{items:?}");
        // In reading order, each a little larger than its receipt and close to where it lies.
        let mm = |v: u32| (v as f32 / per_mm as f32).round() as i32;
        for (item, (x, y, w, h)) in
            items
                .iter()
                .zip([(15, 20, 70, 110), (115, 30, 60, 60), (40, 170, 120, 80)])
        {
            assert!((mm(item[0]) - (x - 3)).abs() <= 2, "{item:?}");
            assert!((mm(item[1]) - (y - 3)).abs() <= 2, "{item:?}");
            assert!((mm(item[2]) - (w + 6)).abs() <= 3, "{item:?}");
            assert!((mm(item[3]) - (h + 6)).abs() <= 3, "{item:?}");
        }

        // A normal page of text is one item; an empty glass none. A black lid works too.
        assert_eq!(items_on_glass(&text_page(), 72).len(), 1);
        let empty = DynamicImage::ImageLuma8(GrayImage::from_pixel(400, 500, Luma([250])));
        assert!(items_on_glass(&empty, 100).is_empty());
        let mut dark = GrayImage::from_pixel(210 * per_mm, 150 * per_mm, Luma([8]));
        put_receipt(&mut dark, 20, 20, 60, 90, per_mm);
        put_receipt(&mut dark, 120, 30, 60, 90, per_mm);
        assert_eq!(
            items_on_glass(&DynamicImage::ImageLuma8(dark), dpi).len(),
            2
        );
    }

    #[test]
    fn brightness_and_contrast_change_the_page() {
        let gray = DynamicImage::ImageLuma8(GrayImage::from_pixel(4, 4, Luma([100])));
        assert_eq!(adjust(&gray, 0, 0).to_luma8(), gray.to_luma8());
        assert_eq!(adjust(&gray, 40, 0).to_luma8().get_pixel(0, 0).0[0], 140);
        assert!(adjust(&gray, 0, 50).to_luma8().get_pixel(0, 0).0[0] < 100);
    }
}
