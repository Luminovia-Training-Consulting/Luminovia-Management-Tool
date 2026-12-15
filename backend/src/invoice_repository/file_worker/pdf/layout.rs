use rustybuzz::{Face, UnicodeBuffer, shape};

const MAX_WIDTH: f32 = 506.0;

pub(super) fn width(text: &str, size: f32, face: &Face<'_>) -> Option<f32> {
    if !size.is_finite() || size <= 0.0 {
        return None;
    }
    let mut buffer = UnicodeBuffer::new();
    buffer.push_str(text);
    let shaped = shape(face, &[], buffer);
    if shaped.glyph_infos().iter().any(|glyph| glyph.glyph_id == 0) {
        return None;
    }
    let advance: i64 = shaped
        .glyph_positions()
        .iter()
        .map(|position| i64::from(position.x_advance))
        .sum();
    let upem = face.units_per_em();
    if upem <= 0 {
        return None;
    }
    let result = advance as f32 * size / upem as f32;
    result.is_finite().then_some(result)
}

/// Wrap at a fixed width, retaining all non-linebreak characters. Tabs and CR
/// match the renderer's replacement with spaces; LF creates an explicit line.
pub(super) fn wrap(text: &str, size: f32, face: &Face<'_>) -> Option<Vec<String>> {
    if !size.is_finite() || size <= 0.0 {
        return None;
    }
    let normalized: Vec<char> = text
        .chars()
        .map(|character| {
            if matches!(character, '\r' | '\t') {
                ' '
            } else {
                character
            }
        })
        .collect();
    let mut output = Vec::new();
    let mut paragraph_start = 0usize;
    for paragraph_end in (0..=normalized.len())
        .filter(|index| *index == normalized.len() || normalized[*index] == '\n')
    {
        wrap_paragraph(
            &normalized[paragraph_start..paragraph_end],
            size,
            face,
            &mut output,
        )?;
        paragraph_start = paragraph_end.saturating_add(1);
    }
    Some(output)
}

fn wrap_paragraph(
    paragraph: &[char],
    size: f32,
    face: &Face<'_>,
    output: &mut Vec<String>,
) -> Option<()> {
    if paragraph.is_empty() {
        output.push(String::new());
        return Some(());
    }
    // Per-scalar advances provide a linear-time wrap estimate. Each finished
    // line is shaped again below, so kerning and ligatures determine the final
    // 506pt boundary without repeatedly shaping every growing prefix.
    let mut advances = Vec::with_capacity(paragraph.len());
    for character in paragraph {
        let glyph = face.glyph_index(*character)?;
        let advance = face.glyph_hor_advance(glyph)?;
        advances.push(f32::from(advance) * size / face.units_per_em() as f32);
    }
    let mut start = 0usize;
    while start < paragraph.len() {
        let mut end = start;
        let mut estimate = 0.0f32;
        let mut overflow = false;
        while end < paragraph.len() {
            let next = estimate + advances[end];
            if end > start && next > MAX_WIDTH {
                overflow = true;
                break;
            }
            estimate = next;
            end += 1;
        }
        if end == start {
            end += 1;
        }
        let mut candidate_end = if overflow {
            whitespace_break(paragraph, start, end).unwrap_or(end)
        } else {
            end
        };
        if candidate_end <= start {
            candidate_end = end;
        }
        loop {
            let candidate = chars_to_string(&paragraph[start..candidate_end]);
            if width(&candidate, size, face)? <= MAX_WIDTH || candidate_end == start + 1 {
                output.push(candidate);
                start = candidate_end;
                break;
            }
            // Prefix shaping is only used to correct the rare kerning/ligature
            // overflow after the linear estimate. Binary search bounds retries.
            let mut low = start + 1;
            let mut high = candidate_end;
            while low < high {
                let mid = low + (high - low).div_ceil(2);
                let prefix = chars_to_string(&paragraph[start..mid]);
                if width(&prefix, size, face)? <= MAX_WIDTH {
                    low = mid;
                } else {
                    high = mid - 1;
                }
            }
            let corrected = whitespace_break(paragraph, start, low).unwrap_or(low);
            candidate_end = if corrected > start {
                corrected
            } else {
                low.max(start + 1)
            };
        }
    }
    Some(())
}

fn whitespace_break(text: &[char], start: usize, end: usize) -> Option<usize> {
    text[start..end]
        .iter()
        .rposition(|character| *character == ' ')
        .map(|relative| start + relative + 1)
        .filter(|break_after| *break_after > start)
}

fn chars_to_string(chars: &[char]) -> String {
    chars.iter().collect()
}
