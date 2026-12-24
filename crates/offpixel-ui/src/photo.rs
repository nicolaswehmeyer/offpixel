//! What a photo file says about itself, read before it is decoded: a phone stores upright pictures lying down, with a note
//! how to turn them, and a picture that is too large would take the memory of the TV.

/// More than any phone takes in one shot by default. Decoded, this is 200 MB.
const MAX_PIXELS: u64 = 50_000_000;

/// How many quarters clockwise the picture has to be turned. Nothing if it is too large to show.
pub fn turn(file: &[u8]) -> Option<u8> {
    if let Some(png) = file.strip_prefix(b"\x89PNG\r\n\x1a\n") {
        let side =
            |at: usize| Some(u32::from_be_bytes(png.get(at..at + 4)?.try_into().ok()?) as u64);
        return (side(8)? * side(12)? <= MAX_PIXELS).then_some(0);
    }
    let mut quarters = 0;
    let mut at = 2;
    // The segments of a JPEG: a marker, a length, the content.
    while let Some(&[0xff, marker, a, b]) = file.get(at..at + 4) {
        let content = at + 4..at + 2 + u16::from_be_bytes([a, b]) as usize;
        let segment = file.get(content.clone()).unwrap_or(&[]);
        match marker {
            0xe1 => quarters = orientation(segment).unwrap_or(quarters),
            // Start of the picture: precision, height, width.
            0xc0..=0xc3 | 0xc5..=0xc7 | 0xc9..=0xcb | 0xcd..=0xcf => {
                let side = |at: usize| {
                    Some(u16::from_be_bytes(segment.get(at..at + 2)?.try_into().ok()?) as u64)
                };
                return (side(1)? * side(3)? <= MAX_PIXELS).then_some(quarters);
            }
            0xda => break,
            _ => {}
        }
        at = content.end;
    }
    Some(quarters)
}

/// The orientation tag of an Exif segment, as quarters. Mirrored pictures are shown as they are.
fn orientation(segment: &[u8]) -> Option<u8> {
    let tiff = segment.strip_prefix(b"Exif\0\0")?;
    let little = tiff.starts_with(b"II");
    let u16_at = |at: usize| {
        let b = tiff.get(at..at + 2)?.try_into().ok()?;
        Some(if little {
            u16::from_le_bytes(b)
        } else {
            u16::from_be_bytes(b)
        })
    };
    let u32_at = |at: usize| {
        let b = tiff.get(at..at + 4)?.try_into().ok()?;
        Some(if little {
            u32::from_le_bytes(b)
        } else {
            u32::from_be_bytes(b)
        } as usize)
    };
    let directory = u32_at(4)?;
    let entry = (0..u16_at(directory)? as usize)
        .map(|i| directory + 2 + i * 12)
        .find(|e| u16_at(*e) == Some(0x0112))?;
    Some(match u16_at(entry + 8)? {
        6 => 1,
        3 => 2,
        8 => 3,
        _ => 0,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn jpeg(orientation: u8, w: u16, h: u16) -> Vec<u8> {
        let mut exif = b"Exif\0\0MM\0\x2a\0\0\0\x08\0\x01\x01\x12\0\x03\0\0\0\x01\0".to_vec();
        exif.extend([orientation, 0, 0, 0, 0, 0, 0]);
        let mut file = vec![0xff, 0xd8, 0xff, 0xe1, 0, exif.len() as u8 + 2];
        file.extend(exif);
        file.extend([0xff, 0xc0, 0, 9, 8]);
        file.extend(h.to_be_bytes());
        file.extend(w.to_be_bytes());
        file.extend([3, 0]);
        file
    }

    #[test]
    fn finds_out_how_to_turn_a_photo() {
        assert_eq!(
            [1, 6, 3, 8].map(|o| turn(&jpeg(o, 4000, 3000))),
            [Some(0), Some(1), Some(2), Some(3)]
        );
    }

    #[test]
    fn leaves_out_what_is_too_large() {
        assert_eq!(turn(&jpeg(1, 12000, 9000)), None);
        let mut png = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR".to_vec();
        png.extend(20_000u32.to_be_bytes());
        png.extend(20_000u32.to_be_bytes());
        assert_eq!(turn(&png), None);
    }

    #[test]
    fn broken_files_do_no_harm() {
        let whole = jpeg(6, 4000, 3000);
        for end in 0..whole.len() {
            turn(&whole[..end]);
        }
        assert_eq!(turn(b"not a picture"), Some(0));
    }
}
