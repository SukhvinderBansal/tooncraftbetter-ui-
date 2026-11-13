//! Colours: sRGB with straight alpha, and the premultiplied bytes the pixels keep.

/// A colour in sRGB, straight (not premultiplied) alpha, each part 0..1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rgba {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

impl Rgba {
    pub const BLACK: Rgba = Rgba::new(0.0, 0.0, 0.0, 1.0);
    pub const WHITE: Rgba = Rgba::new(1.0, 1.0, 1.0, 1.0);
    pub const TRANSPARENT: Rgba = Rgba::new(0.0, 0.0, 0.0, 0.0);

    pub const fn new(r: f32, g: f32, b: f32, a: f32) -> Rgba {
        Rgba { r, g, b, a }
    }

    /// An opaque colour from `0xRRGGBB`.
    pub fn from_rgb_hex(hex: u32) -> Rgba {
        let part = |shift: u32| ((hex >> shift) & 0xFF) as f32 / 255.0;
        Rgba::new(part(16), part(8), part(0), 1.0)
    }

    /// Each part kept within 0..1 (not a number counts as 0).
    pub fn clamped(self) -> Rgba {
        let c = |v: f32| if v.is_finite() { v.clamp(0.0, 1.0) } else { 0.0 };
        Rgba::new(c(self.r), c(self.g), c(self.b), c(self.a))
    }

    pub fn with_alpha(self, a: f32) -> Rgba {
        Rgba { a, ..self }
    }

    /// The colour as premultiplied bytes, as pixels keep it.
    pub fn premultiplied_bytes(self) -> [u8; 4] {
        let c = self.clamped();
        let byte = |v: f32| (v * 255.0).round() as u8;
        [byte(c.r * c.a), byte(c.g * c.a), byte(c.b * c.a), byte(c.a)]
    }

    /// `0xRRGGBB`, alpha left out.
    pub fn rgb_hex(self) -> u32 {
        let c = self.clamped();
        let byte = |v: f32| u32::from((v * 255.0).round() as u8);
        (byte(c.r) << 16) | (byte(c.g) << 8) | byte(c.b)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_round_trips_and_premultiplies() {
        let c = Rgba::from_rgb_hex(0xE5432B);
        assert_eq!(c.rgb_hex(), 0xE5432B);
        assert_eq!(c.with_alpha(0.5).premultiplied_bytes(), [115, 34, 22, 128]);
        assert_eq!(Rgba::new(f32::NAN, 2.0, -1.0, 1.0).premultiplied_bytes(), [0, 255, 0, 255]);
    }
}
