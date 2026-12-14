// JSONB renders the numeric value of the transmitted token with its adjusted
// decimal scale. Moving the decimal point on digits avoids a second f64 round.
pub(super) fn append(out: &mut String, token: &str) -> Option<()> {
    let unsigned = token.strip_prefix('-').unwrap_or(token);
    let (mantissa, exponent) = match unsigned.split_once(['E', 'e']) {
        Some((mantissa, exponent)) => (mantissa, exponent.parse::<i32>().ok()?),
        None => (unsigned, 0),
    };
    let offset = mantissa.find('.').unwrap_or(mantissa.len());
    let digits = mantissa.replace('.', "");
    let significant = digits.trim_start_matches('0');
    let skipped = digits.len() - significant.len();
    let point = i32::try_from(offset)
        .ok()?
        .checked_add(exponent)?
        .checked_sub(i32::try_from(skipped).ok()?)?;
    let count = i32::try_from(significant.len()).ok()?;
    // Unconstrained PostgreSQL numeric limits. Reject before allocating padding.
    if point > 131_072 || count.checked_sub(point)? > 16_383 {
        return None;
    }
    if token.starts_with('-') && !significant.is_empty() {
        out.push('-');
    }
    if point <= 0 || significant.is_empty() {
        out.push('0');
        if point < 0 || !significant.is_empty() {
            out.push('.');
            out.extend(std::iter::repeat_n('0', (-point) as usize));
            out.push_str(significant);
        }
    } else if point >= count {
        out.push_str(significant);
        out.extend(std::iter::repeat_n('0', (point - count) as usize));
    } else {
        let (integer, fraction) = significant.split_at(point as usize);
        out.push_str(integer);
        out.push('.');
        out.push_str(fraction);
    }
    Some(())
}
