//! Zooming into the page preview: what part of the page is shown, and how that changes when
//! the wheel turns under the pointer or the page is dragged. Positions are fractions of the
//! page (0.0 to 1.0), so nothing here depends on pixels.

/// The furthest one can zoom in.
pub const MAX: f32 = 10.0;

/// The view on a page: how far zoomed in (1.0 shows all of it) and what is in the middle.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    pub zoom: f32,
    pub center: [f32; 2],
}

impl Default for View {
    fn default() -> Self {
        Self {
            zoom: 1.0,
            center: [0.5, 0.5],
        }
    }
}

impl View {
    pub fn is_zoomed(&self) -> bool {
        self.zoom > 1.001
    }

    /// Keeps the zoom in range and the view on the page.
    fn settled(mut self) -> Self {
        self.zoom = self.zoom.clamp(1.0, MAX);
        let half = 0.5 / self.zoom;
        for c in &mut self.center {
            *c = c.clamp(half, 1.0 - half);
        }
        self
    }

    /// The part of the page shown: `[left, top, right, bottom]`.
    pub fn shown(&self) -> [f32; 4] {
        let half = 0.5 / self.zoom;
        [
            self.center[0] - half,
            self.center[1] - half,
            self.center[0] + half,
            self.center[1] + half,
        ]
    }

    /// Zooms by `factor`, keeping the spot under the pointer where it is. `pointer` is where
    /// the pointer is in the preview (0.0 to 1.0 across and down).
    pub fn zoomed(self, factor: f32, pointer: [f32; 2]) -> Self {
        let zoom = (self.zoom * factor).clamp(1.0, MAX);
        let mut center = self.center;
        for i in 0..2 {
            center[i] += (pointer[i] - 0.5) * (1.0 / self.zoom - 1.0 / zoom);
        }
        Self { zoom, center }.settled()
    }

    /// Moves the page by a drag of `by`, as fractions of the preview.
    pub fn dragged(self, by: [f32; 2]) -> Self {
        Self {
            zoom: self.zoom,
            center: [
                self.center[0] - by[0] / self.zoom,
                self.center[1] - by[1] / self.zoom,
            ],
        }
        .settled()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: [f32; 4], b: [f32; 4]) -> bool {
        a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-4)
    }

    #[test]
    fn zooming_keeps_the_spot_under_the_pointer() {
        let all = View::default();
        assert!(close(all.shown(), [0.0, 0.0, 1.0, 1.0]));
        assert!(!all.is_zoomed());

        // Twice as large around the middle: the middle half.
        let middle = all.zoomed(2.0, [0.5, 0.5]);
        assert!(close(middle.shown(), [0.25, 0.25, 0.75, 0.75]));
        // Around the top left corner: the corner stays the corner.
        let corner = all.zoomed(2.0, [0.0, 0.0]);
        assert!(close(corner.shown(), [0.0, 0.0, 0.5, 0.5]));
        // The spot at a quarter stays at a quarter of the preview.
        let quarter = all.zoomed(4.0, [0.25, 0.75]);
        let s = quarter.shown();
        assert!((s[0] + 0.25 * (s[2] - s[0]) - 0.25).abs() < 1e-4);
        assert!((s[1] + 0.75 * (s[3] - s[1]) - 0.75).abs() < 1e-4);
    }

    #[test]
    fn the_view_stays_on_the_page() {
        // Not further out than the whole page, not further in than the limit.
        assert_eq!(View::default().zoomed(0.2, [0.3, 0.3]), View::default());
        assert_eq!(View::default().zoomed(1000.0, [0.5, 0.5]).zoom, MAX);
        // Dragging stops at the edge.
        let zoomed = View::default().zoomed(2.0, [0.5, 0.5]);
        assert!(close(
            zoomed.dragged([5.0, 0.0]).shown(),
            [0.0, 0.25, 0.5, 0.75]
        ));
        assert!(close(
            zoomed.dragged([-0.2, -0.2]).shown(),
            [0.35, 0.35, 0.85, 0.85]
        ));
        // Zooming out from a corner brings the page back into view.
        let out = View::default()
            .zoomed(4.0, [1.0, 1.0])
            .zoomed(0.25, [0.0, 0.0]);
        assert_eq!(out, View::default());
    }
}
