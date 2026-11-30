//! Kleine, selbst gezeichnete Linienicons – ohne zusätzliche Abhängigkeit.

use eframe::egui::{self, Color32, Pos2, Rect, Sense, Stroke, Vec2};

#[derive(Clone, Copy, Debug)]
pub enum Icon {
    Scan,
    Pages,
    Profiles,
    Settings,
    Archive,
    Refresh,
    RotateLeft,
    RotateRight,
    Undo,
    Redo,
    Trash,
    Warning,
}

pub fn show(ui: &mut egui::Ui, icon: Icon, size: f32, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    let p = ui.painter_at(rect);
    let c = rect.center();
    let s = size;
    let stroke = Stroke::new((s * 0.075).max(1.2), color);
    let thin = Stroke::new((s * 0.055).max(1.0), color);

    match icon {
        Icon::Scan => {
            p.rect_stroke(
                Rect::from_center_size(c, Vec2::new(s * 0.78, s * 0.48)),
                3,
                stroke,
                egui::StrokeKind::Outside,
            );
            p.line_segment(
                [
                    Pos2::new(c.x - s * 0.36, c.y + s * 0.31),
                    Pos2::new(c.x + s * 0.36, c.y + s * 0.31),
                ],
                stroke,
            );
            p.line_segment(
                [
                    Pos2::new(c.x - s * 0.23, c.y - s * 0.31),
                    Pos2::new(c.x + s * 0.23, c.y - s * 0.31),
                ],
                stroke,
            );
            p.circle_filled(Pos2::new(c.x + s * 0.24, c.y + s * 0.04), s * 0.035, color);
        }
        Icon::Pages => {
            p.rect_stroke(
                Rect::from_center_size(
                    c - Vec2::new(s * 0.05, s * 0.02),
                    Vec2::new(s * 0.52, s * 0.68),
                ),
                3,
                thin,
                egui::StrokeKind::Outside,
            );
            p.rect_filled(
                Rect::from_center_size(
                    c + Vec2::new(s * 0.07, s * 0.06),
                    Vec2::new(s * 0.52, s * 0.68),
                ),
                3,
                ui.visuals().panel_fill,
            );
            p.rect_stroke(
                Rect::from_center_size(
                    c + Vec2::new(s * 0.07, s * 0.06),
                    Vec2::new(s * 0.52, s * 0.68),
                ),
                3,
                stroke,
                egui::StrokeKind::Outside,
            );
            for y in [-0.12, 0.02, 0.16] {
                p.line_segment(
                    [
                        Pos2::new(c.x - s * 0.04, c.y + s * y),
                        Pos2::new(c.x + s * 0.25, c.y + s * y),
                    ],
                    thin,
                );
            }
        }
        Icon::Profiles => {
            p.circle_stroke(Pos2::new(c.x, c.y - s * 0.17), s * 0.13, stroke);
            p.line_segment(
                [
                    Pos2::new(c.x - s * 0.27, c.y + s * 0.29),
                    Pos2::new(c.x - s * 0.18, c.y + s * 0.05),
                ],
                thin,
            );
            p.line_segment(
                [
                    Pos2::new(c.x - s * 0.18, c.y + s * 0.05),
                    Pos2::new(c.x, c.y - s * 0.01),
                ],
                thin,
            );
            p.line_segment(
                [
                    Pos2::new(c.x, c.y - s * 0.01),
                    Pos2::new(c.x + s * 0.18, c.y + s * 0.05),
                ],
                thin,
            );
            p.line_segment(
                [
                    Pos2::new(c.x + s * 0.18, c.y + s * 0.05),
                    Pos2::new(c.x + s * 0.27, c.y + s * 0.29),
                ],
                thin,
            );
            p.line_segment(
                [
                    Pos2::new(c.x - s * 0.27, c.y + s * 0.29),
                    Pos2::new(c.x + s * 0.27, c.y + s * 0.29),
                ],
                thin,
            );
        }
        Icon::Settings => {
            p.circle_stroke(c, s * 0.20, stroke);
            p.circle_filled(c, s * 0.06, color);
            for i in 0..8 {
                let a = i as f32 * std::f32::consts::TAU / 8.0;
                let d = Vec2::new(a.cos(), a.sin());
                p.line_segment([c + d * s * 0.25, c + d * s * 0.36], stroke);
            }
        }
        Icon::Refresh => {
            let points: Vec<Pos2> = (0..=24)
                .map(|i| {
                    let a = -0.8 + i as f32 / 24.0 * 5.3;
                    Pos2::new(c.x + a.cos() * s * 0.30, c.y + a.sin() * s * 0.30)
                })
                .collect();
            p.add(egui::Shape::line(points, stroke));
            let tip = Pos2::new(
                c.x + (-0.8_f32).cos() * s * 0.30,
                c.y + (-0.8_f32).sin() * s * 0.30,
            );
            p.add(egui::Shape::convex_polygon(
                vec![
                    tip,
                    tip + Vec2::new(s * 0.16, -s * 0.02),
                    tip + Vec2::new(s * 0.02, s * 0.16),
                ],
                color,
                stroke,
            ));
        }
        Icon::RotateLeft | Icon::RotateRight => {
            let dir = if matches!(icon, Icon::RotateLeft) {
                1.0
            } else {
                -1.0
            };
            let points: Vec<Pos2> = (0..=22)
                .map(|i| {
                    let a = -1.2 + i as f32 / 22.0 * 4.7 * dir;
                    Pos2::new(c.x + a.cos() * s * 0.29, c.y + a.sin() * s * 0.29)
                })
                .collect();
            p.add(egui::Shape::line(points, stroke));
            let a = -1.2_f32;
            let tip = Pos2::new(c.x + a.cos() * s * 0.29, c.y + a.sin() * s * 0.29);
            p.circle_filled(tip, s * 0.055, color);
        }
        Icon::Undo | Icon::Redo => {
            // An arc over the top that ends in an arrowhead; Redo is its mirror image.
            let m = if matches!(icon, Icon::Undo) {
                1.0
            } else {
                -1.0
            };
            let at = |a: f32| Pos2::new(c.x + m * a.cos() * s * 0.28, c.y + a.sin() * s * 0.28);
            let points: Vec<Pos2> = (0..=18).map(|i| at(0.9 - i as f32 / 18.0 * 3.5)).collect();
            p.add(egui::Shape::line(points, stroke));
            let a = -2.6_f32;
            let tip = at(a);
            let dir = Vec2::new(m * a.sin(), -a.cos());
            let side = Vec2::new(m * -a.cos(), -a.sin());
            p.add(egui::Shape::convex_polygon(
                vec![
                    tip + dir * s * 0.17,
                    tip + side * s * 0.11,
                    tip - side * s * 0.11,
                ],
                color,
                Stroke::NONE,
            ));
        }
        Icon::Trash => {
            p.line_segment(
                [
                    Pos2::new(c.x - s * 0.23, c.y - s * 0.20),
                    Pos2::new(c.x + s * 0.23, c.y - s * 0.20),
                ],
                stroke,
            );
            p.line_segment(
                [
                    Pos2::new(c.x - s * 0.13, c.y - s * 0.28),
                    Pos2::new(c.x + s * 0.13, c.y - s * 0.28),
                ],
                stroke,
            );
            p.rect_stroke(
                Rect::from_center_size(c + Vec2::new(0.0, s * 0.06), Vec2::new(s * 0.42, s * 0.48)),
                3,
                stroke,
                egui::StrokeKind::Outside,
            );
            p.line_segment(
                [
                    Pos2::new(c.x - s * 0.10, c.y - s * 0.05),
                    Pos2::new(c.x - s * 0.10, c.y + s * 0.22),
                ],
                thin,
            );
            p.line_segment(
                [
                    Pos2::new(c.x + s * 0.10, c.y - s * 0.05),
                    Pos2::new(c.x + s * 0.10, c.y + s * 0.22),
                ],
                thin,
            );
        }
        Icon::Archive => {
            // A magnifier: a ring and its handle.
            let ring = c - Vec2::new(s * 0.07, s * 0.07);
            p.circle_stroke(ring, s * 0.22, stroke);
            p.line_segment(
                [
                    ring + Vec2::new(s * 0.16, s * 0.16),
                    ring + Vec2::new(s * 0.35, s * 0.35),
                ],
                stroke,
            );
        }
        Icon::Warning => {
            p.add(egui::Shape::convex_polygon(
                vec![
                    Pos2::new(c.x, c.y - s * 0.31),
                    Pos2::new(c.x + s * 0.32, c.y + s * 0.26),
                    Pos2::new(c.x - s * 0.32, c.y + s * 0.26),
                ],
                Color32::TRANSPARENT,
                stroke,
            ));
            p.line_segment(
                [
                    Pos2::new(c.x, c.y - s * 0.10),
                    Pos2::new(c.x, c.y + s * 0.07),
                ],
                stroke,
            );
            p.circle_filled(Pos2::new(c.x, c.y + s * 0.17), s * 0.035, color);
        }
    }
}
