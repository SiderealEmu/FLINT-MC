//! RGBA images for skins: PNG in and out, and the fixes the vanilla Java client applies to a
//! downloaded skin (old 64×32 skins get their left limbs, the base layer becomes opaque).

/// Mojang serves skins of 64×64 or 64×32; nothing a skin or cape needs is larger than this.
const MAX_SIDE: u32 = 1024;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Image {
    pub w: u32,
    pub h: u32,
    /// `w * h` pixels, four bytes each (red, green, blue, alpha), rows from the top.
    pub rgba: Vec<u8>,
}

impl Image {
    pub fn new(w: u32, h: u32) -> Image {
        Image { w, h, rgba: vec![0; (w * h * 4) as usize] }
    }

    /// `None` when the data is not exactly `w * h` pixels.
    pub fn from_rgba(w: u32, h: u32, rgba: &[u8]) -> Option<Image> {
        (w > 0 && h > 0 && w <= MAX_SIDE && h <= MAX_SIDE && rgba.len() == (w * h * 4) as usize).then(|| Image { w, h, rgba: rgba.to_vec() })
    }

    #[inline]
    pub fn get(&self, x: u32, y: u32) -> [u8; 4] {
        let i = ((y * self.w + x) * 4) as usize;
        [self.rgba[i], self.rgba[i + 1], self.rgba[i + 2], self.rgba[i + 3]]
    }

    #[inline]
    pub fn set(&mut self, x: u32, y: u32, p: [u8; 4]) {
        let i = ((y * self.w + x) * 4) as usize;
        self.rgba[i..i + 4].copy_from_slice(&p);
    }

    /// Decode a PNG of any colour type into RGBA.
    pub fn decode_png(bytes: &[u8]) -> Result<Image, String> {
        Image::decode_png_within(bytes, MAX_SIDE)
    }

    /// The same for one that may have other limits, in pixels each way.
    pub fn decode_png_within(bytes: &[u8], most: u32) -> Result<Image, String> {
        let mut dec = png::Decoder::new_with_limits(std::io::Cursor::new(bytes), png::Limits { bytes: 8 << 20 });
        dec.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
        let mut reader = dec.read_info().map_err(|e| e.to_string())?;
        let (w, h) = (reader.info().width, reader.info().height);
        if w == 0 || h == 0 || w > most || h > most {
            return Err(format!("image of {w}x{h} is refused"));
        }
        let size = reader.output_buffer_size().ok_or("image too large")?;
        let mut buf = vec![0u8; size];
        let info = reader.next_frame(&mut buf).map_err(|e| e.to_string())?;
        let px = (w * h) as usize;
        let mut rgba = Vec::with_capacity(px * 4);
        match info.color_type {
            png::ColorType::Rgba => rgba.extend_from_slice(&buf[..px * 4]),
            png::ColorType::Rgb => buf[..px * 3].chunks_exact(3).for_each(|c| rgba.extend_from_slice(&[c[0], c[1], c[2], 0xff])),
            png::ColorType::Grayscale => buf[..px].iter().for_each(|&g| rgba.extend_from_slice(&[g, g, g, 0xff])),
            png::ColorType::GrayscaleAlpha => buf[..px * 2].chunks_exact(2).for_each(|c| rgba.extend_from_slice(&[c[0], c[0], c[0], c[1]])),
            png::ColorType::Indexed => return Err("palette was not expanded".into()),
        }
        Ok(Image { w, h, rgba })
    }

    pub fn encode_png(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.rgba.len() / 2 + 128);
        let mut enc = png::Encoder::new(&mut out, self.w, self.h);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        // Writing into a Vec cannot fail.
        if let Ok(mut w) = enc.write_header() {
            let _ = w.write_image_data(&self.rgba);
        }
        out
    }

    /// Copy `src`'s rectangle `from` (x, y, w, h) onto this image's rectangle `to`, scaling by
    /// nearest pixel; `flip` mirrors it left to right.
    pub fn blit(&mut self, src: &Image, from: [u32; 4], to: [u32; 4], flip: bool) {
        let [sx, sy, sw, sh] = from;
        let [dx, dy, dw, dh] = to;
        if sw == 0 || sh == 0 || dw == 0 || dh == 0 || sx + sw > src.w || sy + sh > src.h || dx + dw > self.w || dy + dh > self.h {
            return;
        }
        for y in 0..dh {
            let v = sy + ((2 * y + 1) * sh / (2 * dh)).min(sh - 1);
            for x in 0..dw {
                let u = ((2 * x + 1) * sw / (2 * dw)).min(sw - 1);
                let u = sx + if flip { sw - 1 - u } else { u };
                self.set(dx + x, dy + y, src.get(u, v));
            }
        }
    }

    /// This image at another size (nearest pixel).
    pub fn scaled(&self, w: u32, h: u32) -> Image {
        let mut out = Image::new(w, h);
        out.blit(self, [0, 0, self.w, self.h], [0, 0, w, h], false);
        out
    }

    fn clear(&mut self, x0: u32, y0: u32, x1: u32, y1: u32) {
        for y in y0..y1.min(self.h) {
            for x in x0..x1.min(self.w) {
                self.set(x, y, [0; 4]);
            }
        }
    }

    /// Vanilla `NativeImage.copyRect` within one image: the rectangle at (x, y) is copied
    /// `dx`, `dy` further, mirrored left to right.
    fn copy_mirrored(&mut self, x: u32, y: u32, dx: i32, dy: i32, w: u32, h: u32) {
        for j in 0..h {
            for i in 0..w {
                let p = self.get(x + i, y + j);
                self.set((x as i32 + dx) as u32 + (w - 1 - i), (y as i32 + dy) as u32 + j, p);
            }
        }
    }

    fn opaque(&mut self, x0: u32, y0: u32, x1: u32, y1: u32) {
        for y in y0..y1.min(self.h) {
            for x in x0..x1.min(self.w) {
                self.rgba[((y * self.w + x) * 4 + 3) as usize] = 0xff;
            }
        }
    }
}

/// A Java skin as the vanilla client shows it (`SkinTextureDownloader.processLegacySkin`):
/// always 64×64, a 64×32 skin's left arm and leg mirrored from the right ones, the base layer
/// opaque. `None` for any other size (the client refuses those too).
pub fn java_skin(img: &Image) -> Option<Image> {
    if img.w != 64 || (img.h != 32 && img.h != 64) {
        return None;
    }
    let legacy = img.h == 32;
    let mut out = Image::new(64, 64);
    out.rgba[..img.rgba.len()].copy_from_slice(&img.rgba);
    if legacy {
        out.clear(0, 32, 64, 64);
        for (x, y, dx, dy, w, h) in [
            (4, 16, 16, 32, 4, 4),
            (8, 16, 16, 32, 4, 4),
            (0, 20, 24, 32, 4, 12),
            (4, 20, 16, 32, 4, 12),
            (8, 20, 8, 32, 4, 12),
            (12, 20, 16, 32, 4, 12),
            (44, 16, -8, 32, 4, 4),
            (48, 16, -8, 32, 4, 4),
            (40, 20, 0, 32, 4, 12),
            (44, 20, -8, 32, 4, 12),
            (48, 20, -16, 32, 4, 12),
            (52, 20, -8, 32, 4, 12),
        ] {
            out.copy_mirrored(x, y, dx, dy, w, h);
        }
    }
    out.opaque(0, 0, 32, 16);
    if legacy {
        // "Notch transparency hack": an old skin with a fully opaque hat area has no hat.
        let solid = (0..32).all(|y| (32..64).all(|x| out.get(x, y)[3] >= 128));
        if solid {
            out.clear(32, 0, 64, 32);
        }
    }
    out.opaque(0, 16, 64, 32);
    out.opaque(16, 48, 48, 64);
    Some(out)
}

/// The cape's bit among the shown parts of a skin.
pub const CAPE: u8 = 1;

/// Where each hideable part of a skin is on the picture (x, y, width, height), by its bit
/// (vanilla `PlayerModelPart`): the outer layers of body, arms, legs and head.
const PARTS: [(u8, [u32; 4]); 6] = [
    (2, [16, 32, 24, 16]),   // jacket
    (4, [48, 48, 16, 16]),   // left sleeve
    (8, [40, 32, 16, 16]),   // right sleeve
    (16, [0, 48, 16, 16]),   // left trouser leg
    (32, [0, 32, 16, 16]),   // right trouser leg
    (64, [32, 0, 32, 16]),   // hat
];

/// Take the parts that are not shown off a 64×64 skin.
pub fn hide_parts(img: &mut Image, shown: u8) {
    for (bit, [x, y, w, h]) in PARTS {
        if shown & bit == 0 {
            img.clear(x, y, x + w, y + h);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gradient(w: u32, h: u32) -> Image {
        let mut img = Image::new(w, h);
        for y in 0..h {
            for x in 0..w {
                img.set(x, y, [x as u8, y as u8, (x ^ y) as u8, 0xff]);
            }
        }
        img
    }

    #[test]
    fn png_round_trip() {
        let mut img = gradient(64, 64);
        img.set(40, 3, [1, 2, 3, 0]);
        let png = img.encode_png();
        assert_eq!(&png[1..4], b"PNG");
        assert_eq!(Image::decode_png(&png).unwrap(), img);
        assert!(Image::decode_png(b"not a png").is_err());
    }

    #[test]
    fn legacy_skin_gets_left_limbs() {
        let old = gradient(64, 32);
        let new = java_skin(&old).unwrap();
        assert_eq!((new.w, new.h), (64, 64));
        // The right leg's front (4..8, 20..32) appears mirrored as the left leg's (20..24, 52..64).
        for j in 0..12 {
            for i in 0..4 {
                assert_eq!(new.get(20 + (3 - i), 52 + j), old.get(4 + i, 20 + j));
            }
        }
        // The right arm's front (44..48, 20..32) mirrored as the left arm's (36..40, 52..64).
        for j in 0..12 {
            for i in 0..4 {
                assert_eq!(new.get(36 + (3 - i), 52 + j), old.get(44 + i, 20 + j));
            }
        }
        // The outer side of the right leg (0..4) becomes the outer side of the left (24..28).
        assert_eq!(new.get(27, 52), old.get(0, 20));
        // A fully opaque hat area is the old way of saying "no hat".
        assert_eq!(new.get(40, 4), [0; 4]);
        assert!(java_skin(&gradient(128, 128)).is_none());
    }

    #[test]
    fn modern_skin_keeps_its_overlay_and_gets_an_opaque_base() {
        let mut skin = gradient(64, 64);
        skin.set(10, 10, [9, 9, 9, 0]); // a hole in the face
        skin.set(40, 4, [9, 9, 9, 0]); // a hole in the hat
        let out = java_skin(&skin).unwrap();
        assert_eq!(out.get(10, 10), [9, 9, 9, 0xff]);
        assert_eq!(out.get(40, 4), [9, 9, 9, 0]);
        assert_eq!(out.get(50, 50), skin.get(50, 50));
    }

    #[test]
    fn blit_scales_and_flips() {
        let src = gradient(128, 128);
        let half = src.scaled(64, 64);
        assert_eq!(half.get(10, 20), src.get(21, 41));
        let mut out = Image::new(8, 8);
        out.blit(&src, [0, 0, 4, 4], [0, 0, 4, 4], true);
        assert_eq!(out.get(0, 0), src.get(3, 0));
        // Out of range requests change nothing.
        out.blit(&src, [126, 0, 4, 4], [0, 0, 4, 4], false);
        assert_eq!(out.get(0, 0), src.get(3, 0));
    }

    #[test]
    fn hidden_parts_leave_the_body() {
        let mut img = gradient(64, 64);
        hide_parts(&mut img, 0x7f);
        assert_eq!(img, gradient(64, 64));
        hide_parts(&mut img, 0x7f & !64 & !4);
        // The hat and the left sleeve are gone, the head, the left arm and the jacket are not.
        for (x, y, there) in [(32, 0, false), (63, 15, false), (48, 48, false), (31, 0, true), (47, 48, true), (16, 32, true), (40, 32, true)] {
            assert_eq!(img.get(x, y)[3] != 0, there, "{x} {y}");
        }
    }
}
