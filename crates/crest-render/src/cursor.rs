//! Converts the mouse-cursor shapes Windows hands out with Desktop
//! Duplication into premultiplied BGRA. Platform independent and tested.

/// `DXGI_OUTDUPL_POINTER_SHAPE_TYPE` values.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShapeKind {
    /// 1 bit per pixel: AND mask rows, then XOR mask rows (height is doubled).
    Monochrome,
    /// 32-bit BGRA with straight alpha.
    Color,
    /// 32-bit BGR; the alpha byte is a mask (0 = draw, 0xFF = XOR with screen).
    MaskedColor,
}

impl ShapeKind {
    pub fn from_dxgi(t: u32) -> Option<ShapeKind> {
        match t {
            1 => Some(ShapeKind::Monochrome),
            2 => Some(ShapeKind::Color),
            4 => Some(ShapeKind::MaskedColor),
            _ => None,
        }
    }
}

/// Returns `(width, height, premultiplied BGRA)`.
///
/// Pixels that Windows would *invert* (XOR) can't be reproduced with normal
/// blending; they are drawn white, which is how the text cursor (I-beam)
/// looks on most dark backgrounds.
pub fn to_bgra(
    kind: ShapeKind,
    width: u32,
    height: u32,
    pitch: u32,
    data: &[u8],
) -> Option<(u32, u32, Vec<u8>)> {
    let (w, p) = (width as usize, pitch as usize);
    match kind {
        ShapeKind::Color | ShapeKind::MaskedColor => {
            let h = height as usize;
            if data.len() < p * h || p < w * 4 {
                return None;
            }
            let mut out = Vec::with_capacity(w * h * 4);
            for y in 0..h {
                for x in 0..w {
                    let i = y * p + x * 4;
                    let (b, g, r, a) = (data[i], data[i + 1], data[i + 2], data[i + 3]);
                    let px = match kind {
                        ShapeKind::Color => {
                            let pm = |c: u8| ((c as u16 * a as u16 + 127) / 255) as u8;
                            [pm(b), pm(g), pm(r), a]
                        }
                        _ if a == 0 => [b, g, r, 255],
                        _ if (b | g | r) == 0 => [0, 0, 0, 0], // XOR with black: no change
                        _ => [255, 255, 255, 255],             // XOR: invert, approximated
                    };
                    out.extend_from_slice(&px);
                }
            }
            Some((width, height, out))
        }
        ShapeKind::Monochrome => {
            let h = (height / 2) as usize;
            if data.len() < p * h * 2 || p * 8 < w {
                return None;
            }
            let bit = |row: usize, x: usize| data[row * p + x / 8] & (0x80 >> (x % 8)) != 0;
            let mut out = Vec::with_capacity(w * h * 4);
            for y in 0..h {
                for x in 0..w {
                    let and = bit(y, x);
                    let xor = bit(y + h, x);
                    let px = match (and, xor) {
                        (false, false) => [0, 0, 0, 255],
                        (false, true) => [255, 255, 255, 255],
                        (true, false) => [0, 0, 0, 0],
                        (true, true) => [255, 255, 255, 255], // invert, approximated
                    };
                    out.extend_from_slice(&px);
                }
            }
            Some((width, h as u32, out))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn color_is_premultiplied() {
        // 2×1: opaque red, half-transparent white; pitch with padding.
        let data = [0, 0, 255, 255, 255, 255, 255, 128, 9, 9];
        let (w, h, px) = to_bgra(ShapeKind::Color, 2, 1, 10, &data).unwrap();
        assert_eq!((w, h), (2, 1));
        assert_eq!(&px[0..4], &[0, 0, 255, 255]);
        assert_eq!(&px[4..8], &[128, 128, 128, 128]);
    }

    #[test]
    fn monochrome_masks() {
        // 4×1 cursor → 2 rows (AND, XOR), pitch 1 byte.
        // pixels: AND 0011, XOR 0101 → black, white, transparent, invert
        let data = [0b0011_0000, 0b0101_0000];
        let (w, h, px) = to_bgra(ShapeKind::Monochrome, 4, 2, 1, &data).unwrap();
        assert_eq!((w, h), (4, 1));
        assert_eq!(&px[0..4], &[0, 0, 0, 255]);
        assert_eq!(&px[4..8], &[255, 255, 255, 255]);
        assert_eq!(&px[8..12], &[0, 0, 0, 0]);
        assert_eq!(&px[12..16], &[255, 255, 255, 255]);
    }

    #[test]
    fn masked_color() {
        let data = [10, 20, 30, 0, 0, 0, 0, 255];
        let (_, _, px) = to_bgra(ShapeKind::MaskedColor, 2, 1, 8, &data).unwrap();
        assert_eq!(&px[0..4], &[10, 20, 30, 255]);
        assert_eq!(&px[4..8], &[0, 0, 0, 0]);
    }

    #[test]
    fn short_buffers_are_rejected() {
        assert!(to_bgra(ShapeKind::Color, 4, 4, 16, &[0; 10]).is_none());
        assert!(to_bgra(ShapeKind::Monochrome, 8, 4, 1, &[0; 3]).is_none());
    }
}
