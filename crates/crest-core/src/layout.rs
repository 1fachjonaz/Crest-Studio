//! Turns the scene model into what the GPU draws: for every visible source a
//! 2D matrix that maps the unit square (0..1, 0..1) onto canvas pixels, plus
//! the texture rectangle left after cropping.
//!
//! Pure math, no GPU — so it is tested on every platform.

use crate::scene::{Item, SceneCollection, SceneId};
use crate::source::SourceId;
use crate::transform::Transform;

/// Affine 2D transform: `(x, y) ↦ (a·x + c·y + tx, b·x + d·y + ty)`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Affine {
    pub a: f32,
    pub b: f32,
    pub c: f32,
    pub d: f32,
    pub tx: f32,
    pub ty: f32,
}

impl Affine {
    pub const IDENTITY: Affine = Affine {
        a: 1.0,
        b: 0.0,
        c: 0.0,
        d: 1.0,
        tx: 0.0,
        ty: 0.0,
    };

    pub fn translate(x: f32, y: f32) -> Self {
        Affine {
            tx: x,
            ty: y,
            ..Self::IDENTITY
        }
    }
    pub fn scale(sx: f32, sy: f32) -> Self {
        Affine {
            a: sx,
            d: sy,
            ..Self::IDENTITY
        }
    }
    /// Clockwise in screen space (y points down).
    pub fn rotate_deg(deg: f32) -> Self {
        let (s, c) = deg.to_radians().sin_cos();
        Affine {
            a: c,
            b: s,
            c: -s,
            d: c,
            tx: 0.0,
            ty: 0.0,
        }
    }

    /// `self ∘ other`: apply `other` first, then `self`.
    pub fn then_after(&self, other: &Affine) -> Affine {
        Affine {
            a: self.a * other.a + self.c * other.b,
            b: self.b * other.a + self.d * other.b,
            c: self.a * other.c + self.c * other.d,
            d: self.b * other.c + self.d * other.d,
            tx: self.a * other.tx + self.c * other.ty + self.tx,
            ty: self.b * other.tx + self.d * other.ty + self.ty,
        }
    }

    pub fn apply(&self, x: f32, y: f32) -> (f32, f32) {
        (
            self.a * x + self.c * y + self.tx,
            self.b * x + self.d * y + self.ty,
        )
    }

    /// Inverse, if the matrix is not degenerate — used for hit testing.
    pub fn inverse(&self) -> Option<Affine> {
        let det = self.a * self.d - self.b * self.c;
        if det.abs() < 1e-12 {
            return None;
        }
        let (a, b, c, d) = (self.d / det, -self.b / det, -self.c / det, self.a / det);
        Some(Affine {
            a,
            b,
            c,
            d,
            tx: -(a * self.tx + c * self.ty),
            ty: -(b * self.tx + d * self.ty),
        })
    }
}

/// Matrix of a single item whose source is `w`×`h` pixels, mapping the
/// cropped source in *pixels* (0..cw, 0..ch) to its parent's space.
/// Flips (negative scale) mirror the item in place.
pub fn item_matrix(t: &Transform, w: u32, h: u32) -> Affine {
    let (cw, ch) = t.crop.apply(w, h);
    let (cw, ch) = (cw as f32, ch as f32);
    let half_scaled = (cw * t.scale_x / 2.0, ch * t.scale_y / 2.0);
    let half_abs = (half_scaled.0.abs(), half_scaled.1.abs());
    Affine::translate(t.x + half_abs.0, t.y + half_abs.1)
        .then_after(&Affine::rotate_deg(t.rotation_deg))
        .then_after(&Affine::translate(-half_scaled.0, -half_scaled.1))
        .then_after(&Affine::scale(t.scale_x, t.scale_y))
}

/// A group has no size; its transform scales and rotates around its own
/// origin and then moves it to `(x, y)`.
pub fn group_matrix(t: &Transform) -> Affine {
    Affine::translate(t.x, t.y)
        .then_after(&Affine::rotate_deg(t.rotation_deg))
        .then_after(&Affine::scale(t.scale_x, t.scale_y))
}

/// Texture coordinates `[u0, v0, u1, v1]` after cropping.
pub fn crop_uv(t: &Transform, w: u32, h: u32) -> [f32; 4] {
    if w == 0 || h == 0 {
        return [0.0, 0.0, 1.0, 1.0];
    }
    let c = t.crop;
    let (w, h) = (w as f32, h as f32);
    let u0 = (c.left as f32 / w).min(1.0);
    let v0 = (c.top as f32 / h).min(1.0);
    let u1 = (1.0 - c.right as f32 / w).max(u0);
    let v1 = (1.0 - c.bottom as f32 / h).max(v0);
    [u0, v0, u1, v1]
}

/// One quad for the compositor.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Draw {
    pub source: SourceId,
    /// Maps the unit square onto canvas pixels.
    pub matrix: Affine,
    pub uv: [f32; 4],
}

/// Full matrix for an item inside its groups (`ancestors` outermost first),
/// from the unit square to canvas pixels.
pub fn draw_for(t: &Transform, ancestors: &[&Transform], w: u32, h: u32) -> Affine {
    let (cw, ch) = t.crop.apply(w, h);
    let mut m = item_matrix(t, w, h).then_after(&Affine::scale(cw as f32, ch as f32));
    for g in ancestors.iter().rev() {
        m = group_matrix(g).then_after(&m);
    }
    m
}

/// Everything to draw for a scene, bottom to top. Sources whose size is not
/// known yet (`size_of` returns `None`, e.g. capture not started) or whose
/// crop leaves nothing are skipped.
pub fn render_list(
    coll: &SceneCollection,
    scene: SceneId,
    mut size_of: impl FnMut(SourceId) -> Option<(u32, u32)>,
) -> crate::Result<Vec<Draw>> {
    let mut out = Vec::new();
    coll.visit_visible(scene, |item: &Item, ancestors: &[&Item]| {
        let Some(source) = item.source() else { return };
        let Some((w, h)) = size_of(source) else {
            return;
        };
        let (cw, ch) = item.transform.crop.apply(w, h);
        if cw == 0 || ch == 0 {
            return;
        }
        let anc: Vec<&Transform> = ancestors.iter().map(|a| &a.transform).collect();
        out.push(Draw {
            source,
            matrix: draw_for(&item.transform, &anc, w, h),
            uv: crop_uv(&item.transform, w, h),
        });
    })?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::source::{Rgba, SourceKind};
    use crate::transform::Crop;

    fn close(a: (f32, f32), b: (f32, f32)) -> bool {
        (a.0 - b.0).abs() < 1e-3 && (a.1 - b.1).abs() < 1e-3
    }

    #[test]
    fn identity_item_covers_its_pixels() {
        let m = draw_for(&Transform::default(), &[], 1920, 1080);
        assert!(close(m.apply(0.0, 0.0), (0.0, 0.0)));
        assert!(close(m.apply(1.0, 1.0), (1920.0, 1080.0)));
    }

    #[test]
    fn scale_and_position() {
        let t = Transform {
            x: 100.0,
            y: 50.0,
            scale_x: 0.5,
            scale_y: 0.5,
            ..Default::default()
        };
        let m = draw_for(&t, &[], 400, 200);
        assert!(close(m.apply(0.0, 0.0), (100.0, 50.0)));
        assert!(close(m.apply(1.0, 1.0), (300.0, 150.0)));
    }

    #[test]
    fn rotation_is_around_the_centre_and_matches_bounds() {
        let mut t = Transform {
            x: 10.0,
            y: 20.0,
            ..Default::default()
        };
        t.set_rotation(90.0);
        let m = draw_for(&t, &[], 200, 100);
        // Centre stays where it was: (10+100, 20+50).
        assert!(close(m.apply(0.5, 0.5), (110.0, 70.0)));
        // Top-left corner of the source goes to the top-right after a clockwise turn.
        assert!(close(m.apply(0.0, 0.0), (160.0, -30.0)));
        let (x0, y0, x1, y1) = t.bounds(200, 100);
        let pts = [
            m.apply(0.0, 0.0),
            m.apply(1.0, 0.0),
            m.apply(0.0, 1.0),
            m.apply(1.0, 1.0),
        ];
        let minx = pts.iter().map(|p| p.0).fold(f32::MAX, f32::min);
        let maxy = pts.iter().map(|p| p.1).fold(f32::MIN, f32::max);
        assert!((minx - x0).abs() < 1e-3 && (maxy - y1).abs() < 1e-3);
        let _ = (y0, x1);
    }

    #[test]
    fn flip_stays_in_place() {
        let t = Transform {
            x: 0.0,
            y: 0.0,
            scale_x: -1.0,
            scale_y: 1.0,
            ..Default::default()
        };
        let m = draw_for(&t, &[], 100, 50);
        // Left edge of the source ends up on the right.
        assert!(close(m.apply(0.0, 0.0), (100.0, 0.0)));
        assert!(close(m.apply(1.0, 1.0), (0.0, 50.0)));
    }

    #[test]
    fn crop_changes_size_and_uv() {
        let t = Transform {
            crop: Crop {
                left: 100,
                right: 100,
                top: 0,
                bottom: 50,
            },
            ..Default::default()
        };
        let m = draw_for(&t, &[], 400, 200);
        assert!(close(m.apply(1.0, 1.0), (200.0, 150.0)));
        assert_eq!(crop_uv(&t, 400, 200), [0.25, 0.0, 0.75, 0.75]);
    }

    #[test]
    fn group_transform_applies_to_children() {
        let g = Transform {
            x: 500.0,
            y: 0.0,
            scale_x: 2.0,
            scale_y: 2.0,
            ..Default::default()
        };
        let t = Transform {
            x: 10.0,
            y: 10.0,
            ..Default::default()
        };
        let m = draw_for(&t, &[&g], 10, 10);
        assert!(close(m.apply(0.0, 0.0), (520.0, 20.0)));
        assert!(close(m.apply(1.0, 1.0), (540.0, 40.0)));
    }

    #[test]
    fn inverse_roundtrip() {
        let mut t = Transform {
            x: 33.0,
            y: -7.0,
            scale_x: 1.7,
            scale_y: 0.4,
            ..Default::default()
        };
        t.set_rotation(37.0);
        let m = draw_for(&t, &[], 640, 360);
        let inv = m.inverse().unwrap();
        let p = m.apply(0.3, 0.8);
        assert!(close(inv.apply(p.0, p.1), (0.3, 0.8)));
    }

    #[test]
    fn render_list_skips_unknown_and_hidden() {
        let mut c = SceneCollection::new("C", "S").unwrap();
        let s = c.active_scene();
        let text = SourceKind::Text {
            text: "t".into(),
            font: "f".into(),
            size_px: 10,
            color: Rgba(0, 0, 0, 0),
        };
        let a = c.add_source("A", text.clone()).unwrap();
        let b = c.add_source("B", text.clone()).unwrap();
        let hidden = c.add_source("H", text).unwrap();
        c.add_item(s, a).unwrap();
        c.add_item(s, b).unwrap();
        let h = c.add_item(s, hidden).unwrap();
        c.set_item_visible(s, h, false).unwrap();
        let list = render_list(&c, s, |id| if id == b { None } else { Some((100, 100)) }).unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].source, a);
    }
}
