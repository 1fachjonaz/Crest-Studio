use serde::{Deserialize, Serialize};

/// Pixels cut away from each edge of a source before it is placed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Crop {
    pub left: u32,
    pub top: u32,
    pub right: u32,
    pub bottom: u32,
}

impl Crop {
    /// Size left over after cropping a `w`×`h` source. Never underflows.
    pub fn apply(&self, w: u32, h: u32) -> (u32, u32) {
        (
            w.saturating_sub(self.left.saturating_add(self.right)),
            h.saturating_sub(self.top.saturating_add(self.bottom)),
        )
    }
}

/// Placement of an item on the canvas.
///
/// `x`/`y` is the canvas position of the item's top-left corner (before
/// rotation), rotation happens around the item's centre, in degrees,
/// clockwise.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Transform {
    pub x: f32,
    pub y: f32,
    pub scale_x: f32,
    pub scale_y: f32,
    pub rotation_deg: f32,
    pub crop: Crop,
}

impl Default for Transform {
    fn default() -> Self {
        Self {
            x: 0.0,
            y: 0.0,
            scale_x: 1.0,
            scale_y: 1.0,
            rotation_deg: 0.0,
            crop: Crop::default(),
        }
    }
}

impl Transform {
    /// Rotation normalised to `[0, 360)`.
    pub fn set_rotation(&mut self, deg: f32) {
        let r = deg.rem_euclid(360.0);
        self.rotation_deg = if r >= 360.0 { 0.0 } else { r };
    }

    /// Final on-canvas size of a `w`×`h` source after crop and scale.
    pub fn output_size(&self, w: u32, h: u32) -> (f32, f32) {
        let (cw, ch) = self.crop.apply(w, h);
        (
            cw as f32 * self.scale_x.abs(),
            ch as f32 * self.scale_y.abs(),
        )
    }

    /// Scale the item so a `w`×`h` source fits inside a `cw`×`ch` canvas,
    /// keeping its aspect ratio, centred.
    pub fn fit_to(&mut self, w: u32, h: u32, cw: u32, ch: u32) {
        let (sw, sh) = self.crop.apply(w, h);
        if sw == 0 || sh == 0 {
            return;
        }
        let s = (cw as f32 / sw as f32).min(ch as f32 / sh as f32);
        self.scale_x = s;
        self.scale_y = s;
        self.x = (cw as f32 - sw as f32 * s) / 2.0;
        self.y = (ch as f32 - sh as f32 * s) / 2.0;
    }

    /// Axis-aligned bounding box `(min_x, min_y, max_x, max_y)` of the
    /// rotated item — used for hit testing and selection outlines.
    pub fn bounds(&self, w: u32, h: u32) -> (f32, f32, f32, f32) {
        let (ow, oh) = self.output_size(w, h);
        let (cx, cy) = (self.x + ow / 2.0, self.y + oh / 2.0);
        let (s, c) = self.rotation_deg.to_radians().sin_cos();
        let (hw, hh) = (ow / 2.0, oh / 2.0);
        let ex = (hw * c).abs() + (hh * s).abs();
        let ey = (hw * s).abs() + (hh * c).abs();
        (cx - ex, cy - ey, cx + ex, cy + ey)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crop_never_underflows() {
        let c = Crop {
            left: 900,
            right: 900,
            top: 10,
            bottom: 0,
        };
        assert_eq!(c.apply(1280, 720), (0, 710));
    }

    #[test]
    fn rotation_is_normalised() {
        let mut t = Transform::default();
        t.set_rotation(-90.0);
        assert_eq!(t.rotation_deg, 270.0);
        t.set_rotation(720.0);
        assert_eq!(t.rotation_deg, 0.0);
    }

    #[test]
    fn fit_keeps_aspect_and_centres() {
        let mut t = Transform::default();
        t.fit_to(1280, 1024, 1920, 1080); // 5:4 into 16:9
        let (w, h) = t.output_size(1280, 1024);
        assert!((h - 1080.0).abs() < 0.01);
        assert!((w - 1350.0).abs() < 0.01);
        assert!((t.x - 285.0).abs() < 0.01);
        assert_eq!(t.y, 0.0);
    }

    #[test]
    fn rotated_bounds() {
        let t = Transform {
            rotation_deg: 90.0,
            ..Default::default()
        };
        let (x0, y0, x1, y1) = t.bounds(200, 100);
        assert!((x1 - x0 - 100.0).abs() < 0.01);
        assert!((y1 - y0 - 200.0).abs() < 0.01);
    }
}
