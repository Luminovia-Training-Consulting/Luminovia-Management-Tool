//! Pure parser and fixed-point converter for European Central Bank daily
//! foreign-exchange reference rates (`eurofxref-daily.xml`).

use std::collections::BTreeMap;

use jiff::civil::Date;
use quick_xml::XmlVersion;
use quick_xml::events::{BytesStart, Event};
use quick_xml::reader::Reader;
use serde::{Deserialize, Serialize};

/// Maximum accepted size for an ECB daily XML payload (256 KiB).
pub const MAX_ECB_XML_BYTES: usize = 256 * 1024;

/// Official ECB daily euro foreign-exchange reference rates endpoint.
pub const ECB_DAILY_XML_URL: &str = "https://www.ecb.europa.eu/stats/eurofxref/eurofxref-daily.xml";

const EUR_CODE: &str = "EUR";
const RATE_SCALE: u64 = 1_000_000;
const FALLBACK_AS_OF: &str = "2026-12-01";
const MAX_XML_DEPTH: usize = 32;

/// Origin of an [`FxRateSnapshot`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FxSource {
    EcbLive,
    CachedFallback,
}

/// Single currency exchange rate relative to `EUR`, scaled by `1_000_000`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FxRate {
    pub currency: String,
    pub rate_micros: u64,
    pub rate_str: String,
}

/// Parsed snapshot of EUR-based daily foreign-exchange reference rates.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FxRateSnapshot {
    pub base: String,
    pub as_of: String,
    pub source: FxSource,
    pub rates: BTreeMap<String, FxRate>,
}

/// Result of converting an integer minor-unit amount between two currencies.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FxConversion {
    pub from: String,
    pub to: String,
    pub input_cents: i64,
    pub output_cents: i64,
    pub as_of: String,
    pub source: FxSource,
    pub from_rate_micros: u64,
    pub to_rate_micros: u64,
}

/// Errors produced when parsing ECB XML or converting monetary amounts.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum EcbFxError {
    #[error("ECB FX XML payload is empty")]
    EmptyInput,
    #[error("ECB FX XML payload size {size} exceeds limit {max} bytes")]
    PayloadTooLarge { size: usize, max: usize },
    #[error("malformed ECB FX XML: {0}")]
    MalformedXml(String),
    #[error("ECB FX XML is missing a reference date")]
    MissingDate,
    #[error("invalid ECB FX date: {0}")]
    InvalidDate(String),
    #[error("ECB FX XML contains multiple reference dates")]
    DuplicateDate,
    #[error("invalid ISO currency code: {0}")]
    InvalidCurrency(String),
    #[error("invalid FX rate for {currency}: {raw}")]
    InvalidRate { currency: String, raw: String },
    #[error("duplicate FX rate for currency: {0}")]
    DuplicateCurrency(String),
    #[error("ECB FX XML contains no non-EUR reference rates")]
    MissingRates,
    #[error("unknown currency code: {0}")]
    UnknownCurrency(String),
    #[error("invalid FX rate in snapshot for currency: {0}")]
    InvalidSnapshotRate(String),
    #[error("FX conversion overflowed 64-bit integer cents")]
    Overflow,
}

/// Parses an ECB `eurofxref-daily.xml` payload into a EUR-based rate snapshot
/// using exact integer micro-units (`10^6`) without floating-point arithmetic.
pub fn parse_ecb_daily_xml(xml: &[u8]) -> Result<FxRateSnapshot, EcbFxError> {
    if xml.is_empty() {
        return Err(EcbFxError::EmptyInput);
    }
    if xml.len() > MAX_ECB_XML_BYTES {
        return Err(EcbFxError::PayloadTooLarge {
            size: xml.len(),
            max: MAX_ECB_XML_BYTES,
        });
    }

    let mut reader = Reader::from_reader(xml);
    reader.config_mut().trim_text(true);

    let mut buf = Vec::new();
    let mut depth: usize = 0;
    let mut as_of: Option<String> = None;
    let mut seen_eur = false;
    let mut rates = BTreeMap::new();

    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(ref element)) => {
                depth = depth.checked_add(1).ok_or_else(|| {
                    EcbFxError::MalformedXml("XML nesting depth overflow".to_owned())
                })?;
                if depth > MAX_XML_DEPTH {
                    return Err(EcbFxError::MalformedXml(
                        "XML nesting depth exceeds limit".to_owned(),
                    ));
                }
                if element.local_name().into_inner() == "Cube" {
                    process_cube_element(element, &mut as_of, &mut seen_eur, &mut rates)?;
                }
            }
            Ok(Event::Empty(ref element)) => {
                if element.local_name().into_inner() == "Cube" {
                    process_cube_element(element, &mut as_of, &mut seen_eur, &mut rates)?;
                }
            }
            Ok(Event::End(_)) => {
                if depth == 0 {
                    return Err(EcbFxError::MalformedXml(
                        "unexpected closing tag".to_owned(),
                    ));
                }
                depth -= 1;
            }
            Ok(Event::DocType(_)) => {
                return Err(EcbFxError::MalformedXml(
                    "DTD declarations are not allowed".to_owned(),
                ));
            }
            Ok(Event::Eof) => break,
            Ok(_) => {}
            Err(err) => return Err(EcbFxError::MalformedXml(err.to_string())),
        }
        buf.clear();
    }

    if depth != 0 {
        return Err(EcbFxError::MalformedXml("unclosed XML element".to_owned()));
    }

    let as_of = as_of.ok_or(EcbFxError::MissingDate)?;
    if rates.is_empty() {
        return Err(EcbFxError::MissingRates);
    }

    rates.insert(
        EUR_CODE.to_owned(),
        FxRate {
            currency: EUR_CODE.to_owned(),
            rate_micros: RATE_SCALE,
            rate_str: format_rate_micros(RATE_SCALE),
        },
    );

    Ok(FxRateSnapshot {
        base: EUR_CODE.to_owned(),
        as_of,
        source: FxSource::EcbLive,
        rates,
    })
}

/// Deterministic offline baseline snapshot used when live ECB rates are unavailable.
pub fn fallback_snapshot() -> FxRateSnapshot {
    const BASELINE: [(&str, u64); 5] = [
        (EUR_CODE, RATE_SCALE),
        ("USD", 1_080_000),
        ("CHF", 940_000),
        ("AUD", 1_650_000),
        ("GBP", 840_000),
    ];

    let mut rates = BTreeMap::new();
    for (currency, rate_micros) in BASELINE {
        rates.insert(
            currency.to_owned(),
            FxRate {
                currency: currency.to_owned(),
                rate_micros,
                rate_str: format_rate_micros(rate_micros),
            },
        );
    }

    FxRateSnapshot {
        base: EUR_CODE.to_owned(),
        as_of: FALLBACK_AS_OF.to_owned(),
        source: FxSource::CachedFallback,
        rates,
    }
}

/// Converts an integer cent amount between two currencies in `snapshot` using
/// exact `u128` cross-rate arithmetic via EUR with half-away-from-zero rounding.
pub fn convert_cents(
    amount_cents: i64,
    from: &str,
    to: &str,
    snapshot: &FxRateSnapshot,
) -> Result<FxConversion, EcbFxError> {
    let from_code = from.to_ascii_uppercase();
    let to_code = to.to_ascii_uppercase();

    let from_rate = snapshot
        .rates
        .get(&from_code)
        .ok_or_else(|| EcbFxError::UnknownCurrency(from_code.clone()))?;
    let to_rate = snapshot
        .rates
        .get(&to_code)
        .ok_or_else(|| EcbFxError::UnknownCurrency(to_code.clone()))?;

    if from_rate.rate_micros == 0 {
        return Err(EcbFxError::InvalidSnapshotRate(from_code));
    }
    if to_rate.rate_micros == 0 {
        return Err(EcbFxError::InvalidSnapshotRate(to_code));
    }

    let output_cents = if from_code == to_code {
        amount_cents
    } else {
        cross_convert_cents(amount_cents, from_rate.rate_micros, to_rate.rate_micros)?
    };

    Ok(FxConversion {
        from: from_code,
        to: to_code,
        input_cents: amount_cents,
        output_cents,
        as_of: snapshot.as_of.clone(),
        source: snapshot.source,
        from_rate_micros: from_rate.rate_micros,
        to_rate_micros: to_rate.rate_micros,
    })
}

fn process_cube_element(
    element: &BytesStart<'_>,
    as_of: &mut Option<String>,
    seen_eur: &mut bool,
    rates: &mut BTreeMap<String, FxRate>,
) -> Result<(), EcbFxError> {
    let mut time_attr: Option<String> = None;
    let mut currency_attr: Option<String> = None;
    let mut rate_attr: Option<String> = None;

    for attr_res in element.attributes() {
        let attr = attr_res.map_err(|err| EcbFxError::MalformedXml(err.to_string()))?;
        let key = attr.key.local_name().into_inner();
        match key {
            "time" => {
                if time_attr.is_some() {
                    return Err(EcbFxError::MalformedXml(
                        "duplicate time attribute on Cube".to_owned(),
                    ));
                }
                let value = attr
                    .normalized_value(XmlVersion::Implicit1_0)
                    .map_err(|err| EcbFxError::MalformedXml(err.to_string()))?;
                time_attr = Some(value.into_owned());
            }
            "currency" => {
                if currency_attr.is_some() {
                    return Err(EcbFxError::MalformedXml(
                        "duplicate currency attribute on Cube".to_owned(),
                    ));
                }
                let value = attr
                    .normalized_value(XmlVersion::Implicit1_0)
                    .map_err(|err| EcbFxError::MalformedXml(err.to_string()))?;
                currency_attr = Some(value.into_owned());
            }
            "rate" => {
                if rate_attr.is_some() {
                    return Err(EcbFxError::MalformedXml(
                        "duplicate rate attribute on Cube".to_owned(),
                    ));
                }
                let value = attr
                    .normalized_value(XmlVersion::Implicit1_0)
                    .map_err(|err| EcbFxError::MalformedXml(err.to_string()))?;
                rate_attr = Some(value.into_owned());
            }
            _ => {}
        }
    }

    match (time_attr, currency_attr, rate_attr) {
        (None, None, None) => Ok(()),
        (Some(date_str), None, None) => {
            if as_of.is_some() {
                return Err(EcbFxError::DuplicateDate);
            }
            if parse_iso_date(&date_str).is_none() {
                return Err(EcbFxError::InvalidDate(date_str));
            }
            *as_of = Some(date_str);
            Ok(())
        }
        (None, Some(currency), Some(raw_rate)) => {
            if !is_valid_currency_code(&currency) {
                return Err(EcbFxError::InvalidCurrency(currency));
            }
            let rate_micros =
                parse_rate_micros(&raw_rate).ok_or_else(|| EcbFxError::InvalidRate {
                    currency: currency.clone(),
                    raw: raw_rate.clone(),
                })?;

            if currency == EUR_CODE {
                if *seen_eur {
                    return Err(EcbFxError::DuplicateCurrency(currency));
                }
                if rate_micros != RATE_SCALE {
                    return Err(EcbFxError::InvalidRate {
                        currency,
                        raw: raw_rate,
                    });
                }
                *seen_eur = true;
                return Ok(());
            }

            if rates.contains_key(&currency) {
                return Err(EcbFxError::DuplicateCurrency(currency));
            }

            rates.insert(
                currency.clone(),
                FxRate {
                    currency,
                    rate_micros,
                    rate_str: format_rate_micros(rate_micros),
                },
            );
            Ok(())
        }
        _ => Err(EcbFxError::MalformedXml(
            "invalid Cube attribute combination".to_owned(),
        )),
    }
}

fn is_valid_currency_code(code: &str) -> bool {
    code.len() == 3 && code.bytes().all(|b| b.is_ascii_uppercase())
}

fn parse_iso_date(value: &str) -> Option<Date> {
    let bytes = value.as_bytes();
    if bytes.len() != 10
        || !bytes.iter().enumerate().all(|(idx, byte)| match idx {
            4 | 7 => *byte == b'-',
            _ => byte.is_ascii_digit(),
        })
    {
        return None;
    }
    let year: i16 = value[..4].parse().ok()?;
    if year < 1 {
        return None;
    }
    let month: i8 = value[5..7].parse().ok()?;
    let day: i8 = value[8..].parse().ok()?;
    Date::new(year, month, day).ok()
}

fn parse_rate_micros(raw: &str) -> Option<u64> {
    if raw.is_empty() {
        return None;
    }
    let (int_part, frac_part) = match raw.split_once('.') {
        Some((int_part, frac_part)) => {
            if int_part.is_empty() || frac_part.is_empty() || frac_part.len() > 6 {
                return None;
            }
            (int_part, frac_part)
        }
        None => (raw, ""),
    };
    if !int_part.bytes().all(|b| b.is_ascii_digit())
        || !frac_part.bytes().all(|b| b.is_ascii_digit())
    {
        return None;
    }
    let whole = int_part.parse::<u64>().ok()?;
    let mut micros = whole.checked_mul(RATE_SCALE)?;
    let mut scale = RATE_SCALE / 10;
    for byte in frac_part.bytes() {
        let digit = u64::from(byte - b'0');
        micros = micros.checked_add(digit.checked_mul(scale)?)?;
        scale /= 10;
    }
    if micros == 0 {
        return None;
    }
    Some(micros)
}

fn format_rate_micros(micros: u64) -> String {
    let whole = micros / RATE_SCALE;
    let frac = micros % RATE_SCALE;
    format!("{whole}.{frac:06}")
}

fn cross_convert_cents(
    amount_cents: i64,
    from_rate_micros: u64,
    to_rate_micros: u64,
) -> Result<i64, EcbFxError> {
    let negative = amount_cents < 0;
    let abs_amount = u128::from(amount_cents.unsigned_abs());
    let denom = u128::from(from_rate_micros);
    let numerator = abs_amount
        .checked_mul(u128::from(to_rate_micros))
        .ok_or(EcbFxError::Overflow)?;
    let quotient = numerator / denom;
    let remainder = numerator % denom;
    // Compare remainder >= denom - remainder to round half-away-from-zero without overflow.
    let rounded_abs = if remainder >= denom - remainder {
        quotient.checked_add(1).ok_or(EcbFxError::Overflow)?
    } else {
        quotient
    };

    if negative {
        if rounded_abs == u128::from(i64::MIN.unsigned_abs()) {
            Ok(i64::MIN)
        } else {
            let magnitude = i64::try_from(rounded_abs).map_err(|_| EcbFxError::Overflow)?;
            Ok(-magnitude)
        }
    } else {
        i64::try_from(rounded_abs).map_err(|_| EcbFxError::Overflow)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE_ECB_XML: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<gesmes:Envelope xmlns:gesmes="http://www.gesmes.org/xml/2002-08-01" xmlns="http://www.ecb.int/vocabulary/2002-08-01/eurofxref">
    <gesmes:subject>Reference rates</gesmes:subject>
    <gesmes:Sender>
        <gesmes:name>European Central Bank</gesmes:name>
    </gesmes:Sender>
    <Cube>
        <Cube time='2026-12-01'>
            <Cube currency='USD' rate='1.0842'/>
            <Cube currency='JPY' rate='163'/>
            <Cube currency='CHF' rate='0.93845'/>
            <Cube currency='GBP' rate='0.836125'/>
            <Cube currency='AUD' rate='1.6512'/>
        </Cube>
    </Cube>
</gesmes:Envelope>"#;

    #[test]
    fn parses_authentic_ecb_daily_xml() -> Result<(), EcbFxError> {
        let snapshot = parse_ecb_daily_xml(SAMPLE_ECB_XML.as_bytes())?;
        assert_eq!(snapshot.base, "EUR");
        assert_eq!(snapshot.as_of, "2026-12-01");
        assert_eq!(snapshot.source, FxSource::EcbLive);
        assert_eq!(snapshot.rates.len(), 6);

        let eur = snapshot.rates.get("EUR");
        assert_eq!(
            eur,
            Some(&FxRate {
                currency: "EUR".to_owned(),
                rate_micros: 1_000_000,
                rate_str: "1.000000".to_owned(),
            })
        );
        assert_eq!(
            snapshot
                .rates
                .get("USD")
                .map(|r| (r.rate_micros, r.rate_str.as_str())),
            Some((1_084_200, "1.084200"))
        );
        assert_eq!(
            snapshot
                .rates
                .get("JPY")
                .map(|r| (r.rate_micros, r.rate_str.as_str())),
            Some((163_000_000, "163.000000"))
        );
        assert_eq!(
            snapshot
                .rates
                .get("CHF")
                .map(|r| (r.rate_micros, r.rate_str.as_str())),
            Some((938_450, "0.938450"))
        );
        assert_eq!(
            snapshot
                .rates
                .get("GBP")
                .map(|r| (r.rate_micros, r.rate_str.as_str())),
            Some((836_125, "0.836125"))
        );
        assert_eq!(
            snapshot
                .rates
                .get("AUD")
                .map(|r| (r.rate_micros, r.rate_str.as_str())),
            Some((1_651_200, "1.651200"))
        );
        Ok(())
    }

    #[test]
    fn parses_namespaced_cube_elements() -> Result<(), EcbFxError> {
        let xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<ecb:Envelope xmlns:ecb="http://www.ecb.int/vocabulary/2002-08-01/eurofxref">
    <ecb:Cube>
        <ecb:Cube time="2026-12-02">
            <ecb:Cube currency="USD" rate="1.10"/>
        </ecb:Cube>
    </ecb:Cube>
</ecb:Envelope>"#;
        let snapshot = parse_ecb_daily_xml(xml.as_bytes())?;
        assert_eq!(snapshot.as_of, "2026-12-02");
        assert_eq!(
            snapshot.rates.get("USD").map(|r| r.rate_micros),
            Some(1_100_000)
        );
        assert_eq!(
            snapshot.rates.get("EUR").map(|r| r.rate_micros),
            Some(1_000_000)
        );
        Ok(())
    }

    #[test]
    fn fallback_snapshot_matches_baseline() {
        let snapshot = fallback_snapshot();
        assert_eq!(snapshot.base, "EUR");
        assert_eq!(snapshot.as_of, "2026-12-01");
        assert_eq!(snapshot.source, FxSource::CachedFallback);
        assert_eq!(snapshot.rates.len(), 5);
        assert_eq!(
            snapshot.rates.get("EUR").map(|r| r.rate_str.as_str()),
            Some("1.000000")
        );
        assert_eq!(
            snapshot.rates.get("USD").map(|r| r.rate_str.as_str()),
            Some("1.080000")
        );
        assert_eq!(
            snapshot.rates.get("CHF").map(|r| r.rate_str.as_str()),
            Some("0.940000")
        );
        assert_eq!(
            snapshot.rates.get("AUD").map(|r| r.rate_str.as_str()),
            Some("1.650000")
        );
        assert_eq!(
            snapshot.rates.get("GBP").map(|r| r.rate_str.as_str()),
            Some("0.840000")
        );
    }

    #[test]
    fn converts_cross_rates_and_negative_credit_notes() -> Result<(), EcbFxError> {
        let snapshot = fallback_snapshot();

        let eur_to_usd = convert_cents(10_000, "eur", "usd", &snapshot)?;
        assert_eq!(eur_to_usd.from, "EUR");
        assert_eq!(eur_to_usd.to, "USD");
        assert_eq!(eur_to_usd.output_cents, 10_800);
        assert_eq!(eur_to_usd.from_rate_micros, 1_000_000);
        assert_eq!(eur_to_usd.to_rate_micros, 1_080_000);
        assert_eq!(eur_to_usd.source, FxSource::CachedFallback);

        // 100.00 USD -> EUR: 10000 / 1.08 = 9259.259... -> 9259 cents.
        let usd_to_eur = convert_cents(10_000, "USD", "EUR", &snapshot)?;
        assert_eq!(usd_to_eur.output_cents, 9_259);

        // 1.00 USD -> EUR: 100 / 1.08 = 92.592... -> 93 cents.
        assert_eq!(
            convert_cents(100, "USD", "EUR", &snapshot)?.output_cents,
            93
        );

        // 100.00 USD -> CHF: 10000 * 0.94 / 1.08 = 8703.703... -> 8704 cents.
        assert_eq!(
            convert_cents(10_000, "USD", "CHF", &snapshot)?.output_cents,
            8_704
        );

        // 100.00 CHF -> AUD: 10000 * 1.65 / 0.94 = 17553.191... -> 17553 cents.
        assert_eq!(
            convert_cents(10_000, "CHF", "AUD", &snapshot)?.output_cents,
            17_553
        );

        // 100.00 AUD -> USD: 10000 * 1.08 / 1.65 = 6545.454... -> 6545 cents.
        assert_eq!(
            convert_cents(10_000, "AUD", "USD", &snapshot)?.output_cents,
            6_545
        );

        // Negative credit note uses symmetric half-away-from-zero rounding.
        assert_eq!(
            convert_cents(-10_000, "USD", "CHF", &snapshot)?.output_cents,
            -8_704
        );
        assert_eq!(
            convert_cents(-100, "USD", "EUR", &snapshot)?.output_cents,
            -93
        );

        // Same currency short-circuits without altering value, including i64::MIN.
        assert_eq!(
            convert_cents(i64::MIN, "chf", "CHF", &snapshot)?.output_cents,
            i64::MIN
        );
        Ok(())
    }

    #[test]
    fn rounds_exact_half_away_from_zero() -> Result<(), EcbFxError> {
        let mut rates = BTreeMap::new();
        rates.insert(
            "EUR".to_owned(),
            FxRate {
                currency: "EUR".to_owned(),
                rate_micros: 1_000_000,
                rate_str: "1.000000".to_owned(),
            },
        );
        rates.insert(
            "TST".to_owned(),
            FxRate {
                currency: "TST".to_owned(),
                rate_micros: 2_000_000,
                rate_str: "2.000000".to_owned(),
            },
        );
        let snapshot = FxRateSnapshot {
            base: "EUR".to_owned(),
            as_of: "2026-12-01".to_owned(),
            source: FxSource::EcbLive,
            rates,
        };

        assert_eq!(convert_cents(1, "TST", "EUR", &snapshot)?.output_cents, 1);
        assert_eq!(convert_cents(-1, "TST", "EUR", &snapshot)?.output_cents, -1);
        assert_eq!(convert_cents(3, "TST", "EUR", &snapshot)?.output_cents, 2);
        assert_eq!(convert_cents(-3, "TST", "EUR", &snapshot)?.output_cents, -2);
        Ok(())
    }

    #[test]
    fn rejects_invalid_xml_and_rates() {
        assert_eq!(parse_ecb_daily_xml(b""), Err(EcbFxError::EmptyInput));

        let oversized = vec![b' '; MAX_ECB_XML_BYTES + 1];
        assert_eq!(
            parse_ecb_daily_xml(&oversized),
            Err(EcbFxError::PayloadTooLarge {
                size: MAX_ECB_XML_BYTES + 1,
                max: MAX_ECB_XML_BYTES,
            })
        );

        let missing_date = br#"<Cube><Cube><Cube currency="USD" rate="1.08"/></Cube></Cube>"#;
        assert_eq!(
            parse_ecb_daily_xml(missing_date),
            Err(EcbFxError::MissingDate)
        );

        let invalid_date =
            br#"<Cube><Cube time="2026-02-29"><Cube currency="USD" rate="1.08"/></Cube></Cube>"#;
        assert_eq!(
            parse_ecb_daily_xml(invalid_date),
            Err(EcbFxError::InvalidDate("2026-02-29".to_owned()))
        );

        let zero_rate =
            br#"<Cube><Cube time="2026-12-01"><Cube currency="USD" rate="0.0000"/></Cube></Cube>"#;
        assert_eq!(
            parse_ecb_daily_xml(zero_rate),
            Err(EcbFxError::InvalidRate {
                currency: "USD".to_owned(),
                raw: "0.0000".to_owned(),
            })
        );

        let neg_rate =
            br#"<Cube><Cube time="2026-12-01"><Cube currency="USD" rate="-1.08"/></Cube></Cube>"#;
        assert!(matches!(
            parse_ecb_daily_xml(neg_rate),
            Err(EcbFxError::InvalidRate { .. })
        ));

        let too_many_decimals = br#"<Cube><Cube time="2026-12-01"><Cube currency="USD" rate="1.1234567"/></Cube></Cube>"#;
        assert!(matches!(
            parse_ecb_daily_xml(too_many_decimals),
            Err(EcbFxError::InvalidRate { .. })
        ));

        let lowercase_currency =
            br#"<Cube><Cube time="2026-12-01"><Cube currency="usd" rate="1.08"/></Cube></Cube>"#;
        assert_eq!(
            parse_ecb_daily_xml(lowercase_currency),
            Err(EcbFxError::InvalidCurrency("usd".to_owned()))
        );

        let only_eur =
            br#"<Cube><Cube time="2026-12-01"><Cube currency="EUR" rate="1.0"/></Cube></Cube>"#;
        assert_eq!(parse_ecb_daily_xml(only_eur), Err(EcbFxError::MissingRates));

        let bad_eur = br#"<Cube><Cube time="2026-12-01"><Cube currency="EUR" rate="1.5"/><Cube currency="USD" rate="1.08"/></Cube></Cube>"#;
        assert!(matches!(
            parse_ecb_daily_xml(bad_eur),
            Err(EcbFxError::InvalidRate { .. })
        ));

        let dup_date = br#"<Cube><Cube time="2026-12-01"><Cube currency="USD" rate="1.08"/></Cube><Cube time="2026-12-02"><Cube currency="CHF" rate="0.94"/></Cube></Cube>"#;
        assert_eq!(
            parse_ecb_daily_xml(dup_date),
            Err(EcbFxError::DuplicateDate)
        );

        let dup_currency = br#"<Cube><Cube time="2026-12-01"><Cube currency="USD" rate="1.08"/><Cube currency="USD" rate="1.09"/></Cube></Cube>"#;
        assert_eq!(
            parse_ecb_daily_xml(dup_currency),
            Err(EcbFxError::DuplicateCurrency("USD".to_owned()))
        );

        let malformed =
            br#"<Cube><Cube time="2026-12-01"><Cube currency="USD" rate="1.08"/></Cube></Wrong>"#;
        assert!(matches!(
            parse_ecb_daily_xml(malformed),
            Err(EcbFxError::MalformedXml(_))
        ));

        let unclosed = br#"<Cube><Cube time="2026-12-01"><Cube currency="USD" rate="1.08"/>"#;
        assert!(matches!(
            parse_ecb_daily_xml(unclosed),
            Err(EcbFxError::MalformedXml(_))
        ));

        let doctype = br#"<!DOCTYPE foo><Cube><Cube time="2026-12-01"><Cube currency="USD" rate="1.08"/></Cube></Cube>"#;
        assert!(matches!(
            parse_ecb_daily_xml(doctype),
            Err(EcbFxError::MalformedXml(_))
        ));
    }

    #[test]
    fn rejects_unknown_currency_and_overflow() {
        let snapshot = fallback_snapshot();
        assert_eq!(
            convert_cents(100, "ZZZ", "EUR", &snapshot),
            Err(EcbFxError::UnknownCurrency("ZZZ".to_owned()))
        );
        assert_eq!(
            convert_cents(100, "EUR", "ZZZ", &snapshot),
            Err(EcbFxError::UnknownCurrency("ZZZ".to_owned()))
        );
        assert_eq!(
            convert_cents(100, "ZZZ", "ZZZ", &snapshot),
            Err(EcbFxError::UnknownCurrency("ZZZ".to_owned()))
        );
        assert_eq!(
            convert_cents(i64::MAX, "EUR", "AUD", &snapshot),
            Err(EcbFxError::Overflow)
        );
        assert_eq!(
            convert_cents(i64::MIN, "EUR", "AUD", &snapshot),
            Err(EcbFxError::Overflow)
        );
    }

    #[test]
    fn fx_source_serializes_snake_case() -> Result<(), serde_json::Error> {
        assert_eq!(serde_json::to_string(&FxSource::EcbLive)?, "\"ecb_live\"");
        assert_eq!(
            serde_json::to_string(&FxSource::CachedFallback)?,
            "\"cached_fallback\""
        );
        Ok(())
    }
}
