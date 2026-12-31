const MARKER: u8 = 0xff;
const START_OF_SCAN: u8 = 0xda;
const KEPT: [u8; 3] = [0xe0, 0xe2, 0xee];

pub fn without_details(jpeg: &[u8]) -> Option<Vec<u8>> {
    let (start, mut rest) = jpeg.split_at_checked(2)?;
    if start != [MARKER, 0xd8] {
        return None;
    }
    let mut clean = start.to_vec();
    loop {
        let kind = *rest.get(1)?;
        if rest[0] != MARKER {
            return None;
        }
        if kind == MARKER {
            rest = &rest[1..];
            continue;
        }
        if kind == START_OF_SCAN {
            clean.extend(rest);
            return Some(clean);
        }
        let length = usize::from(u16::from_be_bytes([*rest.get(2)?, *rest.get(3)?]));
        let (segment, after) = rest.split_at_checked(length + 2)?;
        let is_detail = (0xe0..=0xef).contains(&kind) && !KEPT.contains(&kind) || kind == 0xfe;
        if !is_detail {
            clean.extend(segment);
        }
        rest = after;
    }
}

#[cfg(test)]
#[path = "jpeg_test.rs"]
mod tests;
