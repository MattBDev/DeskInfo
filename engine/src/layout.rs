//! # Geometry: where things go on the screen
//!
//! Pure arithmetic on rectangles, with no Windows calls, so it's easy to unit-test. Coordinates
//! are in pixels, with (0, 0) at the top-left and y growing *downwards* (as in Java's AWT/Swing).

use crate::config::{Fit, HAlign, VAlign};

/// A rectangle: its top-left corner (x, y), width and height.
///
/// `#[derive(Clone, Copy)]` makes it a plain value that's copied on assignment, like an `int` in
/// Java, instead of being moved. That's fine for four small numbers.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RectF {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl RectF {
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }
    pub fn right(&self) -> f32 {
        self.x + self.w
    }
    pub fn bottom(&self) -> f32 {
        self.y + self.h
    }
}

/// Where the info panel goes inside the work area (the monitor minus the taskbar).
/// The panel is shrunk if it doesn't fit, and never leaves the work area.
pub fn place_panel(
    work: RectF,
    margin: f32,
    panel_w: f32,
    panel_h: f32,
    h: HAlign,
    v: VAlign,
) -> RectF {
    let w = panel_w.min((work.w - margin * 2.0).max(0.0));
    let hh = panel_h.min((work.h - margin * 2.0).max(0.0));
    let x = match h {
        HAlign::Left => work.x + margin,
        HAlign::Center => work.x + (work.w - w) / 2.0,
        HAlign::Right => work.right() - margin - w,
    };
    let y = match v {
        VAlign::Top => work.y + margin,
        VAlign::Center => work.y + (work.h - hh) / 2.0,
        VAlign::Bottom => work.bottom() - margin - hh,
    };
    RectF::new(x.round(), y.round(), w.round(), hh.round())
}

/// Where a picture of `iw`×`ih` pixels lands inside `area` for each fit mode. The result may be
/// bigger than `area` (Fill crops the overflow) or smaller (Fit leaves bars).
/// Tile is drawn by the renderer; here it just gives the picture's own size at the area's corner.
pub fn fit_image(iw: f32, ih: f32, area: RectF, fit: Fit) -> RectF {
    if iw <= 0.0 || ih <= 0.0 {
        return area;
    }
    let (w, h) = match fit {
        Fit::Stretch => (area.w, area.h),
        Fit::Center | Fit::Tile => (iw, ih),
        Fit::Fit => {
            let s = (area.w / iw).min(area.h / ih);
            (iw * s, ih * s)
        }
        Fit::Fill | Fit::Span => {
            let s = (area.w / iw).max(area.h / ih);
            (iw * s, ih * s)
        }
    };
    if fit == Fit::Tile {
        return RectF::new(area.x, area.y, w, h);
    }
    RectF::new(
        area.x + (area.w - w) / 2.0,
        area.y + (area.h - h) / 2.0,
        w,
        h,
    )
}

/// The x where a line `line_w` wide should start, to be left/centre/right aligned in a box that
/// starts at `x` and is `content_w` wide.
pub fn align_x(x: f32, content_w: f32, line_w: f32, a: HAlign) -> f32 {
    match a {
        HAlign::Left => x,
        HAlign::Center => x + (content_w - line_w) / 2.0,
        HAlign::Right => x + content_w - line_w,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WORK: RectF = RectF::new(0.0, 0.0, 1920.0, 1032.0); // 1080p minus a 48px taskbar

    #[test]
    fn nine_positions() {
        use HAlign::{Left, Right};
        use VAlign::{Bottom, Top};
        let (m, w, h) = (24.0, 300.0, 200.0);
        let cases = [
            (Left, Top, 24.0, 24.0),
            (HAlign::Center, Top, 810.0, 24.0),
            (Right, Top, 1596.0, 24.0),
            (Left, VAlign::Center, 24.0, 416.0),
            (HAlign::Center, VAlign::Center, 810.0, 416.0),
            (Right, VAlign::Center, 1596.0, 416.0),
            (Left, Bottom, 24.0, 808.0),
            (HAlign::Center, Bottom, 810.0, 808.0),
            (Right, Bottom, 1596.0, 808.0),
        ];
        for (ha, va, x, y) in cases {
            let r = place_panel(WORK, m, w, h, ha, va);
            assert_eq!((r.x, r.y, r.w, r.h), (x, y, w, h), "{ha:?} {va:?}");
        }
    }

    #[test]
    fn panel_respects_offset_work_area_and_shrinks() {
        // Taskbar on the left: work area starts at x=62.
        let work = RectF::new(62.0, 0.0, 1858.0, 1080.0);
        let r = place_panel(work, 10.0, 5000.0, 5000.0, HAlign::Left, VAlign::Top);
        assert_eq!(r, RectF::new(72.0, 10.0, 1838.0, 1060.0));
        assert!(r.right() <= work.right() && r.bottom() <= work.bottom());
    }

    #[test]
    fn fill_covers_and_crops() {
        let r = fit_image(
            1000.0,
            500.0,
            RectF::new(0.0, 0.0, 1920.0, 1080.0),
            Fit::Fill,
        );
        assert!(r.w >= 1920.0 && r.h >= 1080.0);
        assert!((r.h - 1080.0).abs() < 0.01 && (r.x + r.w / 2.0 - 960.0).abs() < 0.01);
    }

    #[test]
    fn fit_letterboxes() {
        let r = fit_image(
            1000.0,
            1000.0,
            RectF::new(0.0, 0.0, 1920.0, 1080.0),
            Fit::Fit,
        );
        assert_eq!(r, RectF::new(420.0, 0.0, 1080.0, 1080.0));
    }

    #[test]
    fn center_stretch_tile() {
        let a = RectF::new(0.0, 0.0, 100.0, 100.0);
        assert_eq!(
            fit_image(50.0, 20.0, a, Fit::Center),
            RectF::new(25.0, 40.0, 50.0, 20.0)
        );
        assert_eq!(fit_image(50.0, 20.0, a, Fit::Stretch), a);
        assert_eq!(
            fit_image(50.0, 20.0, a, Fit::Tile),
            RectF::new(0.0, 0.0, 50.0, 20.0)
        );
    }

    #[test]
    fn span_uses_virtual_desktop() {
        // Two 1920x1080 monitors side by side; the right one's slice starts at -1920 in its own coordinates.
        let virt = RectF::new(-1920.0, 0.0, 3840.0, 1080.0);
        let r = fit_image(3840.0, 1080.0, virt, Fit::Span);
        assert_eq!(r, virt);
    }

    #[test]
    fn alignment() {
        assert_eq!(align_x(10.0, 100.0, 40.0, HAlign::Left), 10.0);
        assert_eq!(align_x(10.0, 100.0, 40.0, HAlign::Center), 40.0);
        assert_eq!(align_x(10.0, 100.0, 40.0, HAlign::Right), 70.0);
    }
}
