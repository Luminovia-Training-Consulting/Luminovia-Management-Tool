//! Pure SEPA Credit Transfer validation, EPC text sanitization, and ISO 20022
//! `pain.001.001.09` XML rendering.

use std::collections::HashSet;
use std::io;

use jiff::civil::{Date, Time};
use quick_xml::Writer;
use quick_xml::events::{BytesDecl, BytesText, Event};
use serde::{Deserialize, Serialize};

/// ISO 20022 namespace for SEPA Credit Transfer Initiation (`pain.001.001.09`).
pub const PAIN_001_001_09_NAMESPACE: &str = "urn:iso:std:iso:20022:tech:xsd:pain.001.001.09";

/// Maximum number of credit transfers allowed in a single payout batch.
pub const MAX_BATCH_TRANSFERS: usize = 1000;

/// Maximum single SEPA Credit Transfer amount permitted by the EPC rulebook (€999,999,999.99).
pub const MAX_TRANSFER_AMOUNT_CENTS: i64 = 99_999_999_999;

/// Maximum length of SEPA message and end-to-end identifiers.
pub const MAX_ID_LEN: usize = 35;

/// Maximum length of EPC party names (`InitgPty/Nm`, `Dbtr/Nm`, `Cdtr/Nm`).
pub const MAX_PARTY_NAME_LEN: usize = 70;

/// Maximum length of unstructured remittance information (`RmtInf/Ustrd`).
pub const MAX_REMITTANCE_LEN: usize = 140;

/// Errors produced when validating or rendering SEPA payout batches.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SepaError {
    #[error("invalid IBAN: {0}")]
    InvalidIban(&'static str),
    #[error("invalid BIC: {0}")]
    InvalidBic(&'static str),
    #[error("invalid batch: {0}")]
    InvalidBatch(&'static str),
    #[error("invalid transfer at index {index}: {reason}")]
    InvalidTransfer { index: usize, reason: &'static str },
    #[error("duplicate end-to-end identifier: {0}")]
    DuplicateEndToEndId(String),
    #[error("control sum overflow")]
    ControlSumOverflow,
    #[error("XML serialization failed: {0}")]
    XmlWrite(String),
}

/// A single SEPA credit transfer instruction inside a payout batch.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SepaCreditTransfer {
    pub end_to_end_id: String,
    pub creditor_name: String,
    pub creditor_iban: String,
    #[serde(default)]
    pub creditor_bic: Option<String>,
    pub amount_cents: i64,
    pub remittance_info: String,
}

/// A SEPA `pain.001.001.09` credit transfer batch.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SepaPayoutBatch {
    pub message_id: String,
    pub creation_date_time: String,
    pub requested_execution_date: String,
    pub debtor_name: String,
    pub debtor_iban: String,
    #[serde(default)]
    pub debtor_bic: Option<String>,
    pub batch_booking: bool,
    pub transfers: Vec<SepaCreditTransfer>,
}

/// Validates and normalizes an IBAN according to ISO 13616 / SEPA country
/// lengths and mod-97-10 checksum verification.
pub fn validate_iban(raw: &str) -> Result<String, SepaError> {
    let mut normalized = String::with_capacity(raw.len());
    for ch in raw.chars() {
        if ch == ' ' {
            continue;
        }
        if !ch.is_ascii_alphanumeric() {
            return Err(SepaError::InvalidIban(
                "IBAN must contain only ASCII letters, digits, and spaces",
            ));
        }
        normalized.push(ch.to_ascii_uppercase());
    }

    let bytes = normalized.as_bytes();
    if bytes.len() < 4 {
        return Err(SepaError::InvalidIban("IBAN is too short"));
    }
    if !bytes[0].is_ascii_uppercase() || !bytes[1].is_ascii_uppercase() {
        return Err(SepaError::InvalidIban("country code must be two letters"));
    }
    if !bytes[2].is_ascii_digit() || !bytes[3].is_ascii_digit() {
        return Err(SepaError::InvalidIban("check digits must be numeric"));
    }

    let expected_len = iban_country_length([bytes[0], bytes[1]])
        .ok_or(SepaError::InvalidIban("unsupported IBAN country code"))?;
    if bytes.len() != expected_len {
        return Err(SepaError::InvalidIban("incorrect IBAN length for country"));
    }

    let mut rem: u32 = 0;
    for &byte in bytes[4..].iter().chain(&bytes[..4]) {
        if byte.is_ascii_digit() {
            rem = (rem * 10 + u32::from(byte - b'0')) % 97;
        } else {
            let value = u32::from(byte - b'A' + 10);
            rem = (rem * 100 + value) % 97;
        }
    }
    if rem != 1 {
        return Err(SepaError::InvalidIban("IBAN checksum verification failed"));
    }

    Ok(normalized)
}

/// Validates and normalizes an 8- or 11-character BIC / SWIFT code.
pub fn validate_bic(raw: &str) -> Result<String, SepaError> {
    let mut normalized = String::with_capacity(raw.len());
    for ch in raw.chars() {
        if ch == ' ' {
            continue;
        }
        if !ch.is_ascii_alphanumeric() {
            return Err(SepaError::InvalidBic(
                "BIC must contain only ASCII letters, digits, and spaces",
            ));
        }
        normalized.push(ch.to_ascii_uppercase());
    }

    let bytes = normalized.as_bytes();
    if bytes.len() != 8 && bytes.len() != 11 {
        return Err(SepaError::InvalidBic("BIC must be 8 or 11 characters"));
    }
    if !bytes[..6].iter().all(u8::is_ascii_uppercase) {
        return Err(SepaError::InvalidBic(
            "first 6 BIC characters must be ASCII letters",
        ));
    }

    Ok(normalized)
}

/// Transliterates German umlauts and common accented Latin characters to ASCII,
/// keeps only EPC SEPA allowed characters (`A-Za-z0-9 /-?:().,'+`), collapses
/// whitespace, trims ends, and truncates to `max_len`.
pub fn sanitize_sepa_text(raw: &str, max_len: usize) -> String {
    if max_len == 0 {
        return String::new();
    }

    let mut out = String::with_capacity(raw.len().min(max_len));
    let mut pending_space = false;

    for ch in raw.chars() {
        if ch.is_whitespace() {
            if !out.is_empty() {
                pending_space = true;
            }
            continue;
        }

        if let Some(replacement) = transliterate_latin(ch) {
            if pending_space {
                out.push(' ');
                pending_space = false;
            }
            out.push_str(replacement);
        } else if ch.is_ascii() && is_epc_allowed_byte(ch as u8) {
            if pending_space {
                out.push(' ');
                pending_space = false;
            }
            out.push(ch);
        }
    }

    if out.len() > max_len {
        out.truncate(max_len);
    }
    let trimmed_len = out.trim_end().len();
    out.truncate(trimmed_len);
    out
}

/// Validates a SEPA payout batch and renders it as formatted ISO 20022
/// `pain.001.001.09` XML.
pub fn render_pain_001_001_09(batch: &SepaPayoutBatch) -> Result<String, SepaError> {
    if batch.transfers.is_empty() {
        return Err(SepaError::InvalidBatch(
            "batch must contain at least 1 transfer",
        ));
    }
    if batch.transfers.len() > MAX_BATCH_TRANSFERS {
        return Err(SepaError::InvalidBatch(
            "batch exceeds maximum of 1000 transfers",
        ));
    }

    if !is_valid_epc_identifier(&batch.message_id) {
        return Err(SepaError::InvalidBatch(
            "message_id must be 1..=35 EPC characters without leading/trailing '/' or '//'",
        ));
    }
    if !is_valid_iso_date_time(&batch.creation_date_time) {
        return Err(SepaError::InvalidBatch(
            "creation_date_time must be a valid ISO 8601 timestamp (YYYY-MM-DDTHH:MM:SS)",
        ));
    }
    if !is_valid_iso_date(&batch.requested_execution_date) {
        return Err(SepaError::InvalidBatch(
            "requested_execution_date must be a valid YYYY-MM-DD date",
        ));
    }

    let debtor_name = sanitize_sepa_text(&batch.debtor_name, MAX_PARTY_NAME_LEN);
    if debtor_name.is_empty() {
        return Err(SepaError::InvalidBatch(
            "debtor_name is empty after SEPA sanitization",
        ));
    }
    let debtor_iban = validate_iban(&batch.debtor_iban)?;
    let debtor_bic = batch.debtor_bic.as_deref().map(validate_bic).transpose()?;

    let mut seen_ids = HashSet::with_capacity(batch.transfers.len());
    let mut normalized_transfers = Vec::with_capacity(batch.transfers.len());
    let mut ctrl_sum_cents: i128 = 0;

    for (index, tx) in batch.transfers.iter().enumerate() {
        if !is_valid_epc_identifier(&tx.end_to_end_id) {
            return Err(SepaError::InvalidTransfer {
                index,
                reason: "end_to_end_id must be 1..=35 EPC characters without leading/trailing '/' or '//'",
            });
        }
        if !seen_ids.insert(tx.end_to_end_id.as_str()) {
            return Err(SepaError::DuplicateEndToEndId(tx.end_to_end_id.clone()));
        }

        let creditor_name = sanitize_sepa_text(&tx.creditor_name, MAX_PARTY_NAME_LEN);
        if creditor_name.is_empty() {
            return Err(SepaError::InvalidTransfer {
                index,
                reason: "creditor_name is empty after SEPA sanitization",
            });
        }

        let creditor_iban = validate_iban(&tx.creditor_iban)?;
        let creditor_bic = tx.creditor_bic.as_deref().map(validate_bic).transpose()?;

        if tx.amount_cents <= 0 {
            return Err(SepaError::InvalidTransfer {
                index,
                reason: "amount_cents must be greater than zero",
            });
        }
        if tx.amount_cents > MAX_TRANSFER_AMOUNT_CENTS {
            return Err(SepaError::InvalidTransfer {
                index,
                reason: "amount_cents exceeds EPC SEPA SCT maximum of 999999999.99 EUR",
            });
        }
        ctrl_sum_cents = ctrl_sum_cents
            .checked_add(i128::from(tx.amount_cents))
            .ok_or(SepaError::ControlSumOverflow)?;

        let remittance_info = sanitize_sepa_text(&tx.remittance_info, MAX_REMITTANCE_LEN);
        normalized_transfers.push(NormalizedTransfer {
            end_to_end_id: &tx.end_to_end_id,
            creditor_name,
            creditor_iban,
            creditor_bic,
            amount_formatted: format_decimal_cents(i128::from(tx.amount_cents)),
            remittance_info,
        });
    }

    let nb_of_txs = normalized_transfers.len().to_string();
    let ctrl_sum = format_decimal_cents(ctrl_sum_cents);
    let batch_booking = if batch.batch_booking { "true" } else { "false" };

    let xml_bytes = write_pain_001_document(&PainDocumentContext {
        message_id: &batch.message_id,
        creation_date_time: &batch.creation_date_time,
        requested_execution_date: &batch.requested_execution_date,
        debtor_name: &debtor_name,
        debtor_iban: &debtor_iban,
        debtor_bic: debtor_bic.as_deref(),
        nb_of_txs: &nb_of_txs,
        ctrl_sum: &ctrl_sum,
        batch_booking,
        transfers: &normalized_transfers,
    })
    .map_err(|err| SepaError::XmlWrite(err.to_string()))?;

    String::from_utf8(xml_bytes).map_err(|err| SepaError::XmlWrite(err.to_string()))
}

struct NormalizedTransfer<'a> {
    end_to_end_id: &'a str,
    creditor_name: String,
    creditor_iban: String,
    creditor_bic: Option<String>,
    amount_formatted: String,
    remittance_info: String,
}

struct PainDocumentContext<'a> {
    message_id: &'a str,
    creation_date_time: &'a str,
    requested_execution_date: &'a str,
    debtor_name: &'a str,
    debtor_iban: &'a str,
    debtor_bic: Option<&'a str>,
    nb_of_txs: &'a str,
    ctrl_sum: &'a str,
    batch_booking: &'a str,
    transfers: &'a [NormalizedTransfer<'a>],
}

fn write_pain_001_document(ctx: &PainDocumentContext<'_>) -> io::Result<Vec<u8>> {
    let mut writer = Writer::new_with_indent(Vec::new(), ' ', 2);
    writer.write_event(Event::Decl(BytesDecl::new("1.0", Some("UTF-8"), None)))?;

    writer
        .create_element("Document")
        .with_attribute(("xmlns", PAIN_001_001_09_NAMESPACE))
        .with_attribute(("xmlns:xsi", "http://www.w3.org/2001/XMLSchema-instance"))
        .write_inner_content(|w| {
            w.create_element("CstmrCdtTrfInitn")
                .write_inner_content(|w| {
                    write_group_header(w, ctx)?;
                    w.create_element("PmtInf").write_inner_content(|w| {
                        write_text_element(w, "PmtInfId", ctx.message_id)?;
                        write_text_element(w, "PmtMtd", "TRF")?;
                        write_text_element(w, "BtchBookg", ctx.batch_booking)?;
                        write_text_element(w, "NbOfTxs", ctx.nb_of_txs)?;
                        write_text_element(w, "CtrlSum", ctx.ctrl_sum)?;
                        w.create_element("PmtTpInf").write_inner_content(|w| {
                            w.create_element("SvcLvl").write_inner_content(|w| {
                                write_text_element(w, "Cd", "SEPA")?;
                                Ok(())
                            })?;
                            Ok(())
                        })?;
                        w.create_element("ReqdExctnDt").write_inner_content(|w| {
                            write_text_element(w, "Dt", ctx.requested_execution_date)?;
                            Ok(())
                        })?;
                        w.create_element("Dbtr").write_inner_content(|w| {
                            write_text_element(w, "Nm", ctx.debtor_name)?;
                            Ok(())
                        })?;
                        w.create_element("DbtrAcct").write_inner_content(|w| {
                            w.create_element("Id").write_inner_content(|w| {
                                write_text_element(w, "IBAN", ctx.debtor_iban)?;
                                Ok(())
                            })?;
                            Ok(())
                        })?;
                        write_debtor_agent(w, ctx.debtor_bic)?;
                        write_text_element(w, "ChrgBr", "SLEV")?;

                        for tx in ctx.transfers {
                            write_credit_transfer(w, tx)?;
                        }
                        Ok(())
                    })?;
                    Ok(())
                })?;
            Ok(())
        })?;

    Ok(writer.into_inner())
}

fn write_group_header(w: &mut Writer<Vec<u8>>, ctx: &PainDocumentContext<'_>) -> io::Result<()> {
    w.create_element("GrpHdr").write_inner_content(|w| {
        write_text_element(w, "MsgId", ctx.message_id)?;
        write_text_element(w, "CreDtTm", ctx.creation_date_time)?;
        write_text_element(w, "NbOfTxs", ctx.nb_of_txs)?;
        write_text_element(w, "CtrlSum", ctx.ctrl_sum)?;
        w.create_element("InitgPty").write_inner_content(|w| {
            write_text_element(w, "Nm", ctx.debtor_name)?;
            Ok(())
        })?;
        Ok(())
    })?;
    Ok(())
}

fn write_debtor_agent(w: &mut Writer<Vec<u8>>, debtor_bic: Option<&str>) -> io::Result<()> {
    w.create_element("DbtrAgt").write_inner_content(|w| {
        w.create_element("FinInstnId").write_inner_content(|w| {
            if let Some(bic) = debtor_bic {
                write_text_element(w, "BICFI", bic)?;
            } else {
                // ISO 20022 pain.001.001.09 requires DbtrAgt/FinInstnId even for IBAN-only payouts.
                w.create_element("Othr").write_inner_content(|w| {
                    write_text_element(w, "Id", "NOTPROVIDED")?;
                    Ok(())
                })?;
            }
            Ok(())
        })?;
        Ok(())
    })?;
    Ok(())
}

fn write_credit_transfer(w: &mut Writer<Vec<u8>>, tx: &NormalizedTransfer<'_>) -> io::Result<()> {
    w.create_element("CdtTrfTxInf").write_inner_content(|w| {
        w.create_element("PmtId").write_inner_content(|w| {
            write_text_element(w, "EndToEndId", tx.end_to_end_id)?;
            Ok(())
        })?;
        w.create_element("Amt").write_inner_content(|w| {
            w.create_element("InstdAmt")
                .with_attribute(("Ccy", "EUR"))
                .write_text_content(BytesText::new(&tx.amount_formatted))?;
            Ok(())
        })?;
        if let Some(bic) = tx.creditor_bic.as_deref() {
            w.create_element("CdtrAgt").write_inner_content(|w| {
                w.create_element("FinInstnId").write_inner_content(|w| {
                    write_text_element(w, "BICFI", bic)?;
                    Ok(())
                })?;
                Ok(())
            })?;
        }
        w.create_element("Cdtr").write_inner_content(|w| {
            write_text_element(w, "Nm", &tx.creditor_name)?;
            Ok(())
        })?;
        w.create_element("CdtrAcct").write_inner_content(|w| {
            w.create_element("Id").write_inner_content(|w| {
                write_text_element(w, "IBAN", &tx.creditor_iban)?;
                Ok(())
            })?;
            Ok(())
        })?;
        if !tx.remittance_info.is_empty() {
            w.create_element("RmtInf").write_inner_content(|w| {
                write_text_element(w, "Ustrd", &tx.remittance_info)?;
                Ok(())
            })?;
        }
        Ok(())
    })?;
    Ok(())
}

fn write_text_element(w: &mut Writer<Vec<u8>>, tag: &str, text: &str) -> io::Result<()> {
    w.create_element(tag)
        .write_text_content(BytesText::new(text))?;
    Ok(())
}

fn format_decimal_cents(cents: i128) -> String {
    let whole = cents / 100;
    let frac = (cents % 100).unsigned_abs();
    format!("{whole}.{frac:02}")
}

fn is_epc_allowed_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric()
        || matches!(
            byte,
            b' ' | b'/' | b'-' | b'?' | b':' | b'(' | b')' | b'.' | b',' | b'\'' | b'+'
        )
}

fn is_valid_epc_identifier(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= MAX_ID_LEN
        && value == value.trim()
        && !value.starts_with('/')
        && !value.ends_with('/')
        && !value.contains("//")
        && value.bytes().all(is_epc_allowed_byte)
}

fn is_valid_iso_date(value: &str) -> bool {
    let bytes = value.as_bytes();
    if bytes.len() != 10 || bytes[4] != b'-' || bytes[7] != b'-' {
        return false;
    }
    if !bytes[0..4].iter().all(u8::is_ascii_digit)
        || !bytes[5..7].iter().all(u8::is_ascii_digit)
        || !bytes[8..10].iter().all(u8::is_ascii_digit)
    {
        return false;
    }
    let Ok(year) = value[0..4].parse::<i16>() else {
        return false;
    };
    let Ok(month) = value[5..7].parse::<i8>() else {
        return false;
    };
    let Ok(day) = value[8..10].parse::<i8>() else {
        return false;
    };
    year >= 1 && Date::new(year, month, day).is_ok()
}

fn is_valid_iso_date_time(value: &str) -> bool {
    let raw_bytes = value.as_bytes();
    if raw_bytes.len() < 19 || raw_bytes[10] != b'T' {
        return false;
    }
    if !raw_bytes[..10].iter().all(u8::is_ascii) || !raw_bytes[11..19].iter().all(u8::is_ascii) {
        return false;
    }
    if !is_valid_iso_date(&value[..10]) {
        return false;
    }
    let time_part = &value[11..19];
    let tb = time_part.as_bytes();
    if tb[2] != b':' || tb[5] != b':' {
        return false;
    }
    if !tb[0..2].iter().all(u8::is_ascii_digit)
        || !tb[3..5].iter().all(u8::is_ascii_digit)
        || !tb[6..8].iter().all(u8::is_ascii_digit)
    {
        return false;
    }
    let Ok(hour) = time_part[0..2].parse::<i8>() else {
        return false;
    };
    let Ok(minute) = time_part[3..5].parse::<i8>() else {
        return false;
    };
    let Ok(second) = time_part[6..8].parse::<i8>() else {
        return false;
    };
    if Time::new(hour, minute, second, 0).is_err() {
        return false;
    }

    let mut rest = &value[19..];
    if let Some(after_dot) = rest.strip_prefix('.') {
        let frac_len = after_dot.bytes().take_while(u8::is_ascii_digit).count();
        if frac_len == 0 {
            return false;
        }
        rest = &after_dot[frac_len..];
    }

    if rest.is_empty() || rest == "Z" {
        return true;
    }

    let bytes = rest.as_bytes();
    if bytes.len() == 6 && (bytes[0] == b'+' || bytes[0] == b'-') && bytes[3] == b':' {
        if !bytes[1..3].iter().all(u8::is_ascii_digit)
            || !bytes[4..6].iter().all(u8::is_ascii_digit)
        {
            return false;
        }
        let Ok(off_h) = rest[1..3].parse::<u8>() else {
            return false;
        };
        let Ok(off_m) = rest[4..6].parse::<u8>() else {
            return false;
        };
        return off_h <= 23 && off_m <= 59;
    }

    false
}

fn iban_country_length(code: [u8; 2]) -> Option<usize> {
    match &code {
        b"AD" => Some(24),
        b"AL" => Some(28),
        b"AT" => Some(20),
        b"BE" => Some(16),
        b"BG" => Some(22),
        b"CH" => Some(21),
        b"CY" => Some(28),
        b"CZ" => Some(24),
        b"DE" => Some(22),
        b"DK" => Some(18),
        b"EE" => Some(20),
        b"ES" => Some(24),
        b"FI" => Some(18),
        b"FO" => Some(18),
        b"FR" => Some(27),
        b"GB" => Some(22),
        b"GI" => Some(23),
        b"GL" => Some(18),
        b"GR" => Some(27),
        b"HR" => Some(21),
        b"HU" => Some(28),
        b"IE" => Some(22),
        b"IS" => Some(26),
        b"IT" => Some(27),
        b"LI" => Some(21),
        b"LT" => Some(20),
        b"LU" => Some(20),
        b"LV" => Some(21),
        b"MC" => Some(27),
        b"MD" => Some(24),
        b"ME" => Some(22),
        b"MK" => Some(19),
        b"MT" => Some(31),
        b"NL" => Some(18),
        b"NO" => Some(15),
        b"PL" => Some(28),
        b"PT" => Some(25),
        b"RO" => Some(24),
        b"RS" => Some(22),
        b"SE" => Some(24),
        b"SI" => Some(19),
        b"SK" => Some(24),
        b"SM" => Some(27),
        b"VA" => Some(22),
        _ => None,
    }
}

fn transliterate_latin(ch: char) -> Option<&'static str> {
    match ch {
        'ä' => Some("ae"),
        'ö' => Some("oe"),
        'ü' => Some("ue"),
        'Ä' => Some("Ae"),
        'Ö' => Some("Oe"),
        'Ü' => Some("Ue"),
        'ß' => Some("ss"),
        'ẞ' => Some("SS"),
        'à' | 'á' | 'â' | 'ã' | 'å' | 'ā' | 'ă' | 'ą' => Some("a"),
        'À' | 'Á' | 'Â' | 'Ã' | 'Å' | 'Ā' | 'Ă' | 'Ą' => Some("A"),
        'æ' => Some("ae"),
        'Æ' => Some("AE"),
        'ç' | 'ć' | 'č' => Some("c"),
        'Ç' | 'Ć' | 'Č' => Some("C"),
        'ď' | 'đ' => Some("d"),
        'Ď' | 'Đ' => Some("D"),
        'è' | 'é' | 'ê' | 'ë' | 'ē' | 'ĕ' | 'ė' | 'ę' | 'ě' => Some("e"),
        'È' | 'É' | 'Ê' | 'Ë' | 'Ē' | 'Ĕ' | 'Ė' | 'Ę' | 'Ě' => Some("E"),
        'ì' | 'í' | 'î' | 'ï' | 'ī' | 'ĭ' | 'į' => Some("i"),
        'Ì' | 'Í' | 'Î' | 'Ï' | 'Ī' | 'Ĭ' | 'Į' => Some("I"),
        'ł' => Some("l"),
        'Ł' => Some("L"),
        'ñ' | 'ń' | 'ň' => Some("n"),
        'Ñ' | 'Ń' | 'Ň' => Some("N"),
        'ò' | 'ó' | 'ô' | 'õ' | 'ø' | 'ō' | 'ŏ' | 'ő' => Some("o"),
        'Ò' | 'Ó' | 'Ô' | 'Õ' | 'Ø' | 'Ō' | 'Ŏ' | 'Ő' => Some("O"),
        'œ' => Some("oe"),
        'Œ' => Some("OE"),
        'ř' | 'ŕ' => Some("r"),
        'Ř' | 'Ŕ' => Some("R"),
        'ś' | 'š' | 'ş' | 'ș' => Some("s"),
        'Ś' | 'Š' | 'Ş' | 'Ș' => Some("S"),
        'ť' | 'ţ' | 'ț' => Some("t"),
        'Ť' | 'Ţ' | 'Ț' => Some("T"),
        'ù' | 'ú' | 'û' | 'ū' | 'ŭ' | 'ů' | 'ű' | 'ų' => Some("u"),
        'Ù' | 'Ú' | 'Û' | 'Ū' | 'Ŭ' | 'Ů' | 'Ű' | 'Ų' => Some("U"),
        'ý' | 'ÿ' => Some("y"),
        'Ý' | 'Ÿ' => Some("Y"),
        'ź' | 'ż' | 'ž' => Some("z"),
        'Ź' | 'Ż' | 'Ž' => Some("Z"),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use quick_xml::Reader;

    fn sample_batch() -> SepaPayoutBatch {
        SepaPayoutBatch {
            message_id: "MSG-2026-12-25-001".to_string(),
            creation_date_time: "2026-12-25T10:30:00Z".to_string(),
            requested_execution_date: "2026-12-28".to_string(),
            debtor_name: "Luminovia Training & Consulting GmbH".to_string(),
            debtor_iban: "DE89 3704 0044 0532 0130 00".to_string(),
            debtor_bic: Some("cobadeffxxx".to_string()),
            batch_booking: true,
            transfers: vec![
                SepaCreditTransfer {
                    end_to_end_id: "INV-2026-1001".to_string(),
                    creditor_name: "Müller Großhandel GmbH".to_string(),
                    creditor_iban: "at61 1904 3002 3457 3201".to_string(),
                    creditor_bic: Some("BKAUATWW".to_string()),
                    amount_cents: 123_456,
                    remittance_info: "Rechnung Nr. 1001 für Schulung".to_string(),
                },
                SepaCreditTransfer {
                    end_to_end_id: "INV-2026-1002".to_string(),
                    creditor_name: "Société Générale Zürich".to_string(),
                    creditor_iban: "CH93 0076 2011 6238 5295 7".to_string(),
                    creditor_bic: None,
                    amount_cents: 505,
                    remittance_info: "Honorar März 2026".to_string(),
                },
            ],
        }
    }

    #[test]
    fn validates_sepa_ibans_across_countries() {
        let valid = [
            ("DE89 3704 0044 0532 0130 00", "DE89370400440532013000"),
            ("at61 1904 3002 3457 3201", "AT611904300234573201"),
            ("CH93 0076 2011 6238 5295 7", "CH9300762011623852957"),
            (
                "FR14 2004 1010 0505 0001 3M02 606",
                "FR1420041010050500013M02606",
            ),
            ("NL91 ABNA 0417 1643 00", "NL91ABNA0417164300"),
        ];
        for (input, expected) in valid {
            assert_eq!(validate_iban(input), Ok(expected.to_string()));
        }

        assert!(matches!(
            validate_iban("DE88 3704 0044 0532 0130 00"),
            Err(SepaError::InvalidIban(_))
        ));
        assert!(matches!(
            validate_iban("DE89 3704 0044 0532 0130 0"),
            Err(SepaError::InvalidIban(_))
        ));
        assert!(matches!(
            validate_iban("ZZ89 3704 0044 0532 0130 00"),
            Err(SepaError::InvalidIban(_))
        ));
        assert!(matches!(
            validate_iban("DE89-3704-0044-0532-0130-00"),
            Err(SepaError::InvalidIban(_))
        ));
    }

    #[test]
    fn validates_bics() {
        assert_eq!(validate_bic("cobadeff"), Ok("COBADEFF".to_string()));
        assert_eq!(validate_bic("coba deff xxx"), Ok("COBADEFFXXX".to_string()));
        assert!(matches!(
            validate_bic("COBAD1FF"),
            Err(SepaError::InvalidBic(_))
        ));
        assert!(matches!(
            validate_bic("COBADEF"),
            Err(SepaError::InvalidBic(_))
        ));
        assert!(matches!(
            validate_bic("COBADEFFXX"),
            Err(SepaError::InvalidBic(_))
        ));
        assert!(matches!(
            validate_bic("COBADEFF1234"),
            Err(SepaError::InvalidBic(_))
        ));
    }

    #[test]
    fn sanitizes_epc_text_and_transliterates_umlauts() {
        assert_eq!(
            sanitize_sepa_text("  Müller & Söhne — Größe Überlingen, Café!  ", 70),
            "Mueller Soehne Groesse Ueberlingen, Cafe"
        );
        assert_eq!(sanitize_sepa_text("ÄÖÜäöüß", 20), "AeOeUeaeoeuess");
        assert_eq!(sanitize_sepa_text("ÄÖÜäöüß", 6), "AeOeUe");
        assert_eq!(sanitize_sepa_text("abc def", 4), "abc");
        assert_eq!(sanitize_sepa_text("anything", 0), "");
    }

    #[test]
    fn renders_and_parses_pain_001_001_09_xml() -> Result<(), Box<dyn std::error::Error>> {
        let xml = render_pain_001_001_09(&sample_batch())?;
        assert!(xml.contains(PAIN_001_001_09_NAMESPACE));
        assert!(xml.contains("<Dt>2026-12-28</Dt>"));
        assert!(xml.contains("Ccy=\"EUR\""));

        let mut reader = Reader::from_str(&xml);
        reader.config_mut().trim_text(true);
        let mut stack: Vec<String> = Vec::new();
        let mut values: Vec<(String, String)> = Vec::new();
        let mut saw_eur_attr = false;
        let mut tx_count = 0usize;

        loop {
            match reader.read_event()? {
                Event::Start(start) => {
                    let name = start.name().into_inner().to_string();
                    if name == "CdtTrfTxInf" {
                        tx_count += 1;
                    }
                    if name == "InstdAmt" {
                        for attr in start.attributes() {
                            let attr = attr?;
                            if attr.key.into_inner() == "Ccy"
                                && attr.normalized_value(quick_xml::XmlVersion::Explicit1_0)?
                                    == "EUR"
                            {
                                saw_eur_attr = true;
                            }
                        }
                    }
                    stack.push(name);
                }
                Event::Text(text) => {
                    let path = stack.join("/");
                    values.push((path, text.xml10_content().into_owned()));
                }
                Event::End(_) => {
                    stack.pop();
                }
                Event::Eof => break,
                _ => {}
            }
        }

        assert_eq!(tx_count, 2);
        assert!(saw_eur_attr);
        assert!(stack.is_empty());

        let find_all = |path: &str| -> Vec<&str> {
            values
                .iter()
                .filter(|(p, _)| p == path)
                .map(|(_, v)| v.as_str())
                .collect()
        };

        assert_eq!(
            find_all("Document/CstmrCdtTrfInitn/GrpHdr/NbOfTxs"),
            vec!["2"]
        );
        assert_eq!(
            find_all("Document/CstmrCdtTrfInitn/GrpHdr/CtrlSum"),
            vec!["1239.61"]
        );
        assert_eq!(
            find_all("Document/CstmrCdtTrfInitn/PmtInf/CtrlSum"),
            vec!["1239.61"]
        );
        assert_eq!(
            find_all("Document/CstmrCdtTrfInitn/PmtInf/PmtMtd"),
            vec!["TRF"]
        );
        assert_eq!(
            find_all("Document/CstmrCdtTrfInitn/PmtInf/PmtTpInf/SvcLvl/Cd"),
            vec!["SEPA"]
        );
        assert_eq!(
            find_all("Document/CstmrCdtTrfInitn/PmtInf/ChrgBr"),
            vec!["SLEV"]
        );
        assert_eq!(
            find_all("Document/CstmrCdtTrfInitn/PmtInf/ReqdExctnDt/Dt"),
            vec!["2026-12-28"]
        );
        assert_eq!(
            find_all("Document/CstmrCdtTrfInitn/PmtInf/DbtrAcct/Id/IBAN"),
            vec!["DE89370400440532013000"]
        );
        assert_eq!(
            find_all("Document/CstmrCdtTrfInitn/PmtInf/DbtrAgt/FinInstnId/BICFI"),
            vec!["COBADEFFXXX"]
        );
        assert_eq!(
            find_all("Document/CstmrCdtTrfInitn/PmtInf/CdtTrfTxInf/Amt/InstdAmt"),
            vec!["1234.56", "5.05"]
        );
        assert_eq!(
            find_all("Document/CstmrCdtTrfInitn/PmtInf/CdtTrfTxInf/CdtrAgt/FinInstnId/BICFI"),
            vec!["BKAUATWW"]
        );
        assert_eq!(
            find_all("Document/CstmrCdtTrfInitn/PmtInf/CdtTrfTxInf/RmtInf/Ustrd"),
            vec!["Rechnung Nr. 1001 fuer Schulung", "Honorar Maerz 2026"]
        );
        Ok(())
    }

    #[test]
    fn rejects_duplicate_end_to_end_ids_and_invalid_batches() {
        let mut duplicate = sample_batch();
        duplicate.transfers[1].end_to_end_id = "INV-2026-1001".to_string();
        assert_eq!(
            render_pain_001_001_09(&duplicate),
            Err(SepaError::DuplicateEndToEndId("INV-2026-1001".to_string()))
        );

        let mut empty = sample_batch();
        empty.transfers.clear();
        assert!(matches!(
            render_pain_001_001_09(&empty),
            Err(SepaError::InvalidBatch(_))
        ));

        let mut zero_amount = sample_batch();
        zero_amount.transfers[0].amount_cents = 0;
        assert!(matches!(
            render_pain_001_001_09(&zero_amount),
            Err(SepaError::InvalidTransfer { index: 0, .. })
        ));

        let mut bad_date = sample_batch();
        bad_date.requested_execution_date = "2026-02-30".to_string();
        assert!(matches!(
            render_pain_001_001_09(&bad_date),
            Err(SepaError::InvalidBatch(_))
        ));

        let mut bad_creation = sample_batch();
        bad_creation.creation_date_time = "2026-12-25 10:30:00".to_string();
        assert!(matches!(
            render_pain_001_001_09(&bad_creation),
            Err(SepaError::InvalidBatch(_))
        ));
    }

    #[test]
    fn renders_not_provided_debtor_agent_when_bic_absent() -> Result<(), Box<dyn std::error::Error>>
    {
        let mut batch = sample_batch();
        batch.debtor_bic = None;
        let xml = render_pain_001_001_09(&batch)?;
        assert!(xml.contains("<Id>NOTPROVIDED</Id>"));
        Ok(())
    }

    #[test]
    fn enforces_pain_001_001_09_tag_order_xsi_no_empty_tags_and_max_amount()
    -> Result<(), Box<dyn std::error::Error>> {
        let mut batch = sample_batch();
        batch.debtor_bic = None;
        let xml = render_pain_001_001_09(&batch)?;
        assert!(xml.starts_with("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<Document "));
        assert!(xml.contains("xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\""));
        assert!(!xml.contains("/>"));
        assert!(xml.contains("<Othr>"));
        assert!(xml.contains("<Id>NOTPROVIDED</Id>"));
        assert!(xml.contains("<BICFI>BKAUATWW</BICFI>"));

        let mut reader = Reader::from_str(&xml);
        reader.config_mut().trim_text(true);
        let mut stack: Vec<String> = Vec::new();
        let mut children: std::collections::BTreeMap<String, Vec<String>> =
            std::collections::BTreeMap::new();
        let mut tx_children: Vec<Vec<String>> = Vec::new();
        let mut empty_count = 0usize;

        loop {
            match reader.read_event()? {
                Event::Start(start) => {
                    let name = start.name().into_inner().to_string();
                    if let Some(parent) = stack.last() {
                        if parent == "CdtTrfTxInf" {
                            if let Some(current) = tx_children.last_mut() {
                                current.push(name.clone());
                            }
                        } else {
                            let path = stack.join("/");
                            children.entry(path).or_default().push(name.clone());
                        }
                    }
                    if name == "CdtTrfTxInf" {
                        tx_children.push(Vec::new());
                    }
                    stack.push(name);
                }
                Event::Empty(_) => {
                    empty_count += 1;
                }
                Event::End(_) => {
                    stack.pop();
                }
                Event::Eof => break,
                _ => {}
            }
        }

        assert_eq!(empty_count, 0);
        assert_eq!(
            children.get("Document").map(Vec::as_slice),
            Some(&["CstmrCdtTrfInitn".to_string()][..])
        );
        assert_eq!(
            children.get("Document/CstmrCdtTrfInitn").map(Vec::as_slice),
            Some(&["GrpHdr".to_string(), "PmtInf".to_string()][..])
        );
        assert_eq!(
            children
                .get("Document/CstmrCdtTrfInitn/GrpHdr")
                .map(Vec::as_slice),
            Some(
                &[
                    "MsgId".to_string(),
                    "CreDtTm".to_string(),
                    "NbOfTxs".to_string(),
                    "CtrlSum".to_string(),
                    "InitgPty".to_string(),
                ][..]
            )
        );
        assert_eq!(
            children
                .get("Document/CstmrCdtTrfInitn/PmtInf")
                .map(Vec::as_slice),
            Some(
                &[
                    "PmtInfId".to_string(),
                    "PmtMtd".to_string(),
                    "BtchBookg".to_string(),
                    "NbOfTxs".to_string(),
                    "CtrlSum".to_string(),
                    "PmtTpInf".to_string(),
                    "ReqdExctnDt".to_string(),
                    "Dbtr".to_string(),
                    "DbtrAcct".to_string(),
                    "DbtrAgt".to_string(),
                    "ChrgBr".to_string(),
                    "CdtTrfTxInf".to_string(),
                    "CdtTrfTxInf".to_string(),
                ][..]
            )
        );
        assert_eq!(
            tx_children[0],
            vec!["PmtId", "Amt", "CdtrAgt", "Cdtr", "CdtrAcct", "RmtInf"]
        );
        assert_eq!(
            tx_children[1],
            vec!["PmtId", "Amt", "Cdtr", "CdtrAcct", "RmtInf"]
        );

        let mut at_max = sample_batch();
        at_max.transfers[0].amount_cents = MAX_TRANSFER_AMOUNT_CENTS;
        assert!(render_pain_001_001_09(&at_max).is_ok());

        let mut over_max = sample_batch();
        over_max.transfers[0].amount_cents = MAX_TRANSFER_AMOUNT_CENTS + 1;
        assert!(matches!(
            render_pain_001_001_09(&over_max),
            Err(SepaError::InvalidTransfer { index: 0, .. })
        ));
        Ok(())
    }
}
