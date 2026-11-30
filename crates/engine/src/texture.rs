//! The project file's picture container: `DVTX`, a version byte (2), a flag byte (1), the width
//! and height (u16, little-endian), then the RGBA pixels (width × height × 4 bytes, row by row)
//! compressed as LZ4 blocks (see `applz4`).

use crate::applz4;

const MAGIC: &[u8; 4] = b"DVTX";
const VERSION: u8 = 2;
const FLAG: u8 = 1;
const HEADER: usize = 10;

/// A picture read from or written to the container.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Texture {
    pub width: u16,
    pub height: u16,
    /// RGBA bytes, row by row.
    pub pixels: Vec<u8>,
}

/// Packs `texture` into the container; none when its pixels don't fill its size exactly.
pub fn encode(texture: &Texture) -> Option<Vec<u8>> {
    let expected = usize::from(texture.width) * usize::from(texture.height) * 4;
    if texture.pixels.len() != expected {
        return None;
    }
    let mut out = Vec::with_capacity(HEADER + expected / 4);
    out.extend_from_slice(MAGIC);
    out.push(VERSION);
    out.push(FLAG);
    out.extend_from_slice(&texture.width.to_le_bytes());
    out.extend_from_slice(&texture.height.to_le_bytes());
    out.extend_from_slice(&applz4::encode(&texture.pixels));
    Some(out)
}

/// A container's width and height, read from its header alone; none when it isn't one.
pub fn dimensions(data: &[u8]) -> Option<(u16, u16)> {
    let header = data.get(..HEADER)?;
    if header.get(..4)? != MAGIC {
        return None;
    }
    Some((
        u16::from_le_bytes([*header.get(6)?, *header.get(7)?]),
        u16::from_le_bytes([*header.get(8)?, *header.get(9)?]),
    ))
}

/// Reads a container; none when it isn't one, is damaged, or doesn't hold its size's pixels.
pub fn decode(data: &[u8]) -> Option<Texture> {
    let header = data.get(..HEADER)?;
    if header.get(..4)? != MAGIC {
        return None;
    }
    let width = u16::from_le_bytes([*header.get(6)?, *header.get(7)?]);
    let height = u16::from_le_bytes([*header.get(8)?, *header.get(9)?]);
    let expected = usize::from(width) * usize::from(height) * 4;
    let pixels = applz4::decode(data.get(HEADER..)?, expected)?;
    (pixels.len() == expected).then_some(Texture { width, height, pixels })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_round_trips_through_the_container() {
        let (w, h) = (300u16, 70u16);
        let pixels: Vec<u8> = (0..usize::from(w) * usize::from(h) * 4).map(|i| ((i / 7) % 251) as u8).collect();
        let t = Texture { width: w, height: h, pixels };
        let bytes = encode(&t).unwrap();
        assert_eq!(&bytes[..10], &[b'D', b'V', b'T', b'X', 2, 1, 44, 1, 70, 0]);
        assert_eq!(decode(&bytes), Some(t.clone()));
        // damaged, truncated, or not one at all
        assert!(decode(&bytes[..bytes.len() - 3]).is_none());
        assert!(decode(b"PNG").is_none());
        assert!(encode(&Texture { pixels: vec![0; 3], ..t }).is_none());
    }
}
