use flate2::{Crc, Decompress, FlushDecompress, Status};

const SIGNATURE: &[u8; 8] = b"\x89PNG\r\n\x1a\n";
const MAX_EDGE: u32 = 512;

/// Validate canonical small RGB/RGBA PNG bytes and return their dimensions.
/// Decompression is capped at the exact scanline size plus one byte.
pub(super) fn validate(bytes: &[u8], max_exclusive: usize) -> Option<(u32, u32)> {
    if bytes.len() < 57 || bytes.len() >= max_exclusive || bytes.get(..8)? != SIGNATURE {
        return None;
    }
    let mut at = 8usize;
    let (mut width, mut height, mut channels) = (0u32, 0u32, 0usize);
    let (mut seen_data, mut data_ended, mut ended) = (false, false, false);
    let mut compressed = std::borrow::Cow::Borrowed(&bytes[..0]);
    while at < bytes.len() {
        let header_end = at.checked_add(8)?;
        let length_bytes: [u8; 4] = bytes.get(at..at.checked_add(4)?)?.try_into().ok()?;
        let length = usize::try_from(u32::from_be_bytes(length_bytes)).ok()?;
        let payload_end = header_end.checked_add(length)?;
        let chunk_end = payload_end.checked_add(4)?;
        let chunk_type = bytes.get(at.checked_add(4)?..header_end)?;
        let chunk = bytes.get(header_end..payload_end)?;
        let crc_bytes: [u8; 4] = bytes.get(payload_end..chunk_end)?.try_into().ok()?;
        let mut crc = Crc::new();
        crc.update(chunk_type);
        crc.update(chunk);
        if crc.sum() != u32::from_be_bytes(crc_bytes) {
            return None;
        }
        if chunk_type == b"IHDR" {
            if at != 8 || length != 13 || width != 0 {
                return None;
            }
            width = u32::from_be_bytes(chunk.get(..4)?.try_into().ok()?);
            height = u32::from_be_bytes(chunk.get(4..8)?.try_into().ok()?);
            channels = match chunk[9] {
                6 => 4,
                2 => 3,
                _ => 0,
            };
            if width == 0
                || height == 0
                || width > MAX_EDGE
                || height > MAX_EDGE
                || chunk[8] != 8
                || channels == 0
                || chunk[10] != 0
                || chunk[11] != 0
                || chunk[12] != 0
            {
                return None;
            }
        } else if width == 0 {
            return None;
        } else if chunk_type == b"IDAT" {
            if data_ended {
                return None;
            }
            seen_data = true;
            // The usual single-IDAT image needs no compressed-data copy.
            if compressed.is_empty() {
                compressed = std::borrow::Cow::Borrowed(chunk);
            } else if !chunk.is_empty() {
                let data = compressed.to_mut();
                data.try_reserve(chunk.len()).ok()?;
                data.extend_from_slice(chunk);
            }
        } else if chunk_type == b"IEND" {
            if !seen_data || length != 0 || chunk_end != bytes.len() {
                return None;
            }
            ended = true;
        } else {
            if seen_data {
                data_ended = true;
            }
            let allowed = (chunk_type == b"sRGB" && length == 1 && chunk[0] <= 3)
                || (chunk_type == b"pHYs" && length == 9 && chunk[8] <= 1);
            if !allowed {
                return None;
            }
        }
        at = chunk_end;
    }
    if !ended {
        return None;
    }
    let row = 1usize.checked_add(usize::try_from(width).ok()?.checked_mul(channels)?)?;
    let expected = row.checked_mul(usize::try_from(height).ok()?)?;
    // A read returning EOF alone does not establish that the zlib trailer
    // was present. Require StreamEnd and consumption of the entire payload.
    let mut decoder = Decompress::new(true);
    let mut pixels = vec![0; expected.checked_add(1)?];
    let status = decoder
        .decompress(&compressed, &mut pixels, FlushDecompress::Finish)
        .ok()?;
    if status != Status::StreamEnd
        || decoder.total_in() != compressed.len() as u64
        || decoder.total_out() != expected as u64
        || pixels[..expected].chunks_exact(row).any(|line| line[0] > 4)
    {
        return None;
    }
    Some((width, height))
}
