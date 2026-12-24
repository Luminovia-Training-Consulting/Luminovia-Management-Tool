//! Size limits shared with the existing uncompressed JSONB input contract.
//! These routes accept objects or arrays. No database round trip or second
//! full serialization is needed. Account for alignment in storage order.
use serde_json::{Number, Value};

pub(super) fn fits(value: &Value, limit: usize) -> bool {
    matches!(value, Value::Object(_) | Value::Array(_)) && Budget::new(limit).value(value).is_some()
}

pub(super) fn array_fits(values: &[Value], limit: usize) -> bool {
    Budget::new(limit).array(values).is_some()
}

struct Budget {
    offset: usize,
    limit: usize,
}

impl Budget {
    fn new(limit: usize) -> Self {
        Self { offset: 4, limit } // root varlena header
    }

    fn add(&mut self, bytes: usize) -> Option<()> {
        self.offset = self.offset.checked_add(bytes)?;
        (self.offset <= self.limit).then_some(())
    }

    fn align(&mut self) -> Option<()> {
        self.add((4 - self.offset % 4) % 4)
    }

    fn string(&mut self, text: &str) -> Option<()> {
        self.add(text.len())?;
        (!text.contains('\0')).then_some(())
    }

    fn array(&mut self, values: &[Value]) -> Option<()> {
        self.align()?;
        self.add(4)?; // container header
        self.add(values.len().checked_mul(4)?)?; // entry per element
        values.iter().try_for_each(|value| self.value(value))
    }

    fn value(&mut self, value: &Value) -> Option<()> {
        match value {
            Value::Null | Value::Bool(_) => Some(()),
            Value::String(s) => self.string(s),
            Value::Number(n) => {
                self.align()?;
                self.add(numeric_bytes(n)?)
            }
            Value::Array(a) => self.array(a),
            Value::Object(o) => {
                self.align()?;
                self.add(4)?;
                self.add(o.len().checked_mul(8)?)?; // key and value entries
                // JSONB emits all key bytes before values. Key length then
                // byte order determines where a nested value needs padding.
                for key in o.keys() {
                    self.string(key)?;
                }
                let mut fields: Vec<_> = o.iter().collect();
                fields.sort_unstable_by(|(a, _), (b, _)| {
                    a.len().cmp(&b.len()).then_with(|| a.cmp(b))
                });
                fields.into_iter().try_for_each(|(_, v)| self.value(v))
            }
        }
    }
}

// Numeric stores only significant groups of four decimal digits. Scale
// still includes any trailing zeroes in the exact serialized token.
fn numeric_bytes(number: &Number) -> Option<usize> {
    let text = number.to_string();
    let magnitude = text.trim_start_matches('-');
    let (base, exponent) = match magnitude.split_once(['e', 'E']) {
        Some((base, e)) => (base, e.parse::<i32>().ok()?),
        None => (magnitude, 0),
    };
    let (whole, fraction) = base.split_once('.').unwrap_or((base, ""));
    let scale = i32::try_from(fraction.len())
        .ok()?
        .checked_sub(exponent)?
        .max(0);
    if scale > 16383 {
        return None;
    }
    let point = i32::try_from(whole.len()).ok()?.checked_add(exponent)?;
    let mut significant = whole
        .bytes()
        .chain(fraction.bytes())
        .enumerate()
        .filter(|(_, digit)| *digit != b'0');
    let (weight, groups) = match significant.next() {
        None => (0, 0),
        Some((first, _)) => {
            let last = significant.last().map_or(first, |(index, _)| index);
            let group = |index| {
                point
                    .checked_sub(i32::try_from(index).ok()?)?
                    .checked_sub(1)
                    .map(|n| n.div_euclid(4))
            };
            let weight = group(first)?;
            if weight > 32767 {
                return None;
            }
            (weight, usize::try_from(weight - group(last)? + 1).ok()?)
        }
    };
    let header = if scale <= 63 && (-64..=63).contains(&weight) {
        6
    } else {
        8
    };
    Some(header + 2 * groups)
}
