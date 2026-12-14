//! Finite, nonnegative decimal scores. PostgreSQL numeric's division scale
//! survives in JSONB text and therefore matters for existing review fingerprints.
use super::*;

#[derive(Clone, Copy, Default)]
pub(in crate::invoice_repository) struct Decimal {
    coefficient: i128,
    scale: u32,
}
fn pow(n: u32) -> Result<i128> {
    10i128.checked_pow(n).ok_or(INVALID)
}
impl Decimal {
    pub(super) fn integer(n: i64) -> Result<Self> {
        if n < 0 {
            return Err(INVALID);
        }
        Ok(Self {
            coefficient: i128::from(n),
            scale: 0,
        })
    }
    pub(in crate::invoice_repository) fn parse(text: &str) -> Result<Self> {
        let (whole, frac) = text.split_once('.').unwrap_or((text, ""));
        if whole.is_empty()
            || frac.len() > 28
            || !whole
                .bytes()
                .chain(frac.bytes())
                .all(|n| n.is_ascii_digit())
        {
            return Err(INVALID);
        }
        let coefficient = format!("{whole}{frac}").parse().map_err(|_| INVALID)?;
        Ok(Self {
            coefficient,
            scale: frac.len() as u32,
        })
    }
    pub(in crate::invoice_repository) fn raw(self) -> String {
        if self.scale == 0 {
            return self.coefficient.to_string();
        }
        let n = self.scale as usize;
        let mut digits = format!("{:0width$}", self.coefficient, width = n + 1);
        digits.insert(digits.len() - n, '.');
        digits
    }
    pub(super) fn mul(self, n: i64) -> Result<Self> {
        if n < 0 {
            return Err(INVALID);
        }
        Ok(Self {
            coefficient: self.coefficient.checked_mul(i128::from(n)).ok_or(INVALID)?,
            ..self
        })
    }
    fn at(self, scale: u32) -> Result<i128> {
        self.coefficient
            .checked_mul(pow(scale - self.scale)?)
            .ok_or(INVALID)
    }
    pub(super) fn add(self, other: Self) -> Result<Self> {
        let scale = self.scale.max(other.scale);
        let coefficient = self
            .at(scale)?
            .checked_add(other.at(scale)?)
            .ok_or(INVALID)?;
        Ok(Self { coefficient, scale })
    }
    pub(super) fn greater(self, other: Self) -> Result<bool> {
        let scale = self.scale.max(other.scale);
        Ok(self.at(scale)? > other.at(scale)?)
    }
    pub(super) fn zero(self) -> bool {
        self.coefficient == 0
    }
    // Leading base-10000 digit and weight, matching select_div_scale.
    fn leading(self) -> Result<(i32, i128)> {
        if self.zero() {
            return Ok((0, 0));
        }
        let exponent = self.coefficient.ilog10() as i32 - self.scale as i32;
        let weight = exponent.div_euclid(4);
        let shift = self.scale as i32 + weight * 4;
        let first = if shift >= 0 {
            self.coefficient / pow(shift as u32)?
        } else {
            self.coefficient * pow((-shift) as u32)?
        };
        Ok((weight, first))
    }
    pub(in crate::invoice_repository) fn div(self, other: Self) -> Result<Self> {
        if other.zero() {
            return Err(INVALID);
        }
        let (w1, f1) = self.leading()?;
        let (w2, f2) = other.leading()?;
        let weight = w1 - w2 - i32::from(f1 <= f2);
        let scale = (16 - 4 * weight).max(0) as u32;
        let scale = scale.max(self.scale).max(other.scale);
        if scale > 30 {
            return Err(INVALID);
        }
        let denominator = other.coefficient;
        let mut quotient = self.coefficient / denominator;
        let mut remainder = self.coefficient % denominator;
        for _ in 0..(scale + other.scale - self.scale) {
            remainder = remainder.checked_mul(10).ok_or(INVALID)?;
            quotient = quotient
                .checked_mul(10)
                .and_then(|v| v.checked_add(remainder / denominator))
                .ok_or(INVALID)?;
            remainder %= denominator;
        }
        let up = remainder >= denominator - denominator / 2;
        Ok(Self {
            coefficient: quotient.checked_add(i128::from(up)).ok_or(INVALID)?,
            scale,
        })
    }
    pub(super) fn round(self) -> Result<Self> {
        let coefficient = if self.scale <= 2 {
            self.at(2)?
        } else {
            let divisor = pow(self.scale - 2)?;
            self.coefficient / divisor + i128::from(self.coefficient % divisor >= divisor / 2)
        };
        Ok(Self {
            coefficient,
            scale: 2,
        })
    }
}
