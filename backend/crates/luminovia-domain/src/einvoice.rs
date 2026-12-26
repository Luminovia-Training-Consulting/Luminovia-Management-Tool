//! EN 16931 validation and UN/CEFACT Cross Industry Invoice (CII) XML rendering
//! for ZUGFeRD 2.x (EN 16931 profile) and XRechnung 3.0.

use super::tax_accounting::{
    TaxRule, compute_tax_breakdown, format_au_abn, is_valid_au_abn, is_valid_eu_vat_id,
    normalize_au_abn, reverse_charge_legal_notice,
};
use jiff::civil::Date;
use quick_xml::Writer;
use quick_xml::events::{BytesDecl, BytesText, Event};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::io::Cursor;

const GUIDELINE_EN16931: &str = "urn:cen.eu:en16931:2017";
const GUIDELINE_XRECHNUNG_30: &str =
    "urn:cen.eu:en16931:2017#compliant#urn:xeinkauf.de:kosit:xrechnung_3.0";
const PEPPOL_BUSINESS_PROCESS: &str = "urn:fdc:peppol.eu:2017:poacc:billing:01:1.0";

const MAX_INVOICE_NUMBER_CHARS: usize = 80;
const MAX_LINE_ITEMS: usize = 500;
const MAX_UNIT_CODE_LEN: usize = 10;

/// Supported EN 16931 electronic invoice profiles.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EinvoiceProfile {
    ZugferdEn16931,
    XRechnung30,
}

/// Seller or buyer party metadata for an EN 16931 invoice.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct En16931Party {
    pub name: String,
    pub street: String,
    pub postal_code: String,
    pub city: String,
    pub country_code: String,
    pub vat_id: Option<String>,
    pub tax_number: Option<String>,
    pub iban: Option<String>,
    pub bic: Option<String>,
    pub email: Option<String>,
    #[serde(default)]
    pub contact_name: Option<String>,
    #[serde(default)]
    pub contact_phone: Option<String>,
    #[serde(default)]
    pub contact_email: Option<String>,
    #[serde(default)]
    pub account_number: Option<String>,
}

/// Individual invoice line item priced in integer euro cents.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct En16931LineItem {
    pub id: String,
    pub description: String,
    /// Quantity scaled by 1,000 (1,000 = `1.000` units).
    pub quantity_milli: u64,
    /// UN/ECE Recommendation 20 unit code (for example `"C62"`, `"HUR"`, `"DAY"`).
    pub unit_code: String,
    pub unit_price_cents: i64,
    pub tax_rule: TaxRule,
}

/// Complete EN 16931 invoice or credit-note input model.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct En16931Invoice {
    pub invoice_number: String,
    /// UNTDID 1001 type code: `"380"` (commercial invoice) or `"381"` (credit note).
    pub type_code: String,
    /// ISO calendar date `YYYY-MM-DD`.
    pub issue_date: String,
    /// ISO calendar date `YYYY-MM-DD`.
    pub due_date: String,
    /// Optional ISO calendar delivery date `YYYY-MM-DD` (defaults to `issue_date`).
    #[serde(default)]
    pub delivery_date: Option<String>,
    /// ISO 4217 three-letter uppercase currency code.
    pub currency: String,
    /// Buyer reference / Leitweg-ID (BT-10, mandatory for XRechnung 3.0).
    pub buyer_reference: Option<String>,
    pub seller: En16931Party,
    pub buyer: En16931Party,
    pub lines: Vec<En16931LineItem>,
    pub payment_terms: Option<String>,
    pub notes: Option<String>,
}

/// Aggregated VAT group computed from invoice lines sharing a `TaxRule`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct En16931TaxGroup {
    pub tax_rule: TaxRule,
    pub category_code: String,
    pub rate_bps: u32,
    pub basis_cents: i64,
    pub tax_cents: i64,
    pub exemption_reason_code: Option<String>,
    pub exemption_reason: Option<String>,
}

/// Validated EN 16931 monetary totals satisfying BR-CO-10 through BR-CO-15.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct En16931Totals {
    pub line_extension_total_cents: i64,
    pub tax_total_cents: i64,
    pub grand_total_cents: i64,
    pub tax_groups: Vec<En16931TaxGroup>,
}

/// Validation or XML serialization failure for an EN 16931 document.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum EinvoiceError {
    #[error("invoice number must be non-empty and at most 80 characters")]
    InvalidInvoiceNumber,
    #[error("unsupported invoice type code `{0}` (expected 380 or 381)")]
    UnsupportedTypeCode(String),
    #[error("currency `{0}` must be a 3-letter uppercase ISO 4217 code")]
    InvalidCurrency(String),
    #[error("invalid {field} date `{value}` (expected YYYY-MM-DD)")]
    InvalidDate { field: &'static str, value: String },
    #[error("due date `{due_date}` precedes issue date `{issue_date}`")]
    DueDateBeforeIssueDate {
        issue_date: String,
        due_date: String,
    },
    #[error("XRechnung 3.0 requires a non-empty buyer_reference (Leitweg-ID)")]
    MissingBuyerReference,
    #[error("{role} legal name must be non-empty")]
    EmptyPartyName { role: &'static str },
    #[error("invalid {role} country code `{value}` (expected 2 uppercase ASCII letters)")]
    InvalidCountryCode { role: &'static str, value: String },
    #[error("seller must provide at least one of vat_id or tax_number")]
    MissingSellerTaxIdentifier,
    #[error("invalid {role} VAT ID `{value}`")]
    InvalidVatId { role: &'static str, value: String },
    #[error("buyer EU VAT ID is required for reverse charge (§ 13b UStG)")]
    MissingBuyerVatIdForReverseCharge,
    #[error("seller IBAN failed ISO 13616 mod-97 validation")]
    InvalidSellerIban,
    #[error("seller BIC failed ISO 9362 validation")]
    InvalidSellerBic,
    #[error("XRechnung 3.0 requires a non-empty seller contact_name (BR-DE-2 / BR-DE-5)")]
    MissingSellerContact,
    #[error(
        "XRechnung 3.0 requires a seller contact_phone with at least 3 digits (BR-DE-6 / BR-DE-27)"
    )]
    InvalidSellerContactPhone,
    #[error("XRechnung 3.0 requires a valid seller contact email (BR-DE-7 / BR-DE-28)")]
    InvalidSellerContactEmail,
    #[error("XRechnung 3.0 requires a non-empty {role} {field}")]
    MissingPartyAddressField {
        role: &'static str,
        field: &'static str,
    },
    #[error(
        "XRechnung 3.0 requires a valid {role} electronic address email (PEPPOL-EN16931-R010/R020)"
    )]
    MissingElectronicAddress { role: &'static str },
    #[error("invalid {role} email address format")]
    InvalidEmail { role: &'static str },
    #[error("XRechnung 3.0 requires seller iban or account_number (BR-DE-1 / BR-DE-23-a)")]
    MissingPaymentInstructions,
    #[error("line {0} unit_price_cents must not be negative (BR-27)")]
    NegativeUnitPrice(usize),
    #[error("invalid Australian ABN `{0}`")]
    InvalidSellerAbn(String),
    #[error("invoice must contain between 1 and 500 line items (got {0})")]
    InvalidLineCount(usize),
    #[error("line {0} has an empty id")]
    EmptyLineId(usize),
    #[error("line {0} has an empty description")]
    EmptyLineDescription(usize),
    #[error("line {index} has invalid unit code `{value}`")]
    InvalidLineUnitCode { index: usize, value: String },
    #[error("line {0} must have a positive quantity_milli")]
    NonPositiveQuantity(usize),
    #[error("integer arithmetic overflow while computing invoice totals")]
    ArithmeticOverflow,
    #[error("failed to write CII XML: {0}")]
    XmlWrite(String),
}

/// Formats integer euro cents as an exact two-decimal string (no floats).
pub fn format_cents(cents: i64) -> String {
    let abs = i128::from(cents).unsigned_abs();
    let whole = abs / 100;
    let frac = abs % 100;
    if cents < 0 {
        format!("-{whole}.{frac:02}")
    } else {
        format!("{whole}.{frac:02}")
    }
}

/// Formats a milli-scaled quantity (`1000` = `1.000`) as an exact three-decimal string.
pub fn format_quantity_milli(qty: u64) -> String {
    let whole = qty / 1_000;
    let frac = qty % 1_000;
    format!("{whole}.{frac:03}")
}

fn format_rate_percent(rate_bps: u32) -> String {
    let whole = rate_bps / 100;
    let frac = rate_bps % 100;
    format!("{whole}.{frac:02}")
}

fn parse_iso_date(raw: &str) -> Option<Date> {
    let trimmed = raw.trim();
    let bytes = trimmed.as_bytes();
    if bytes.len() != 10
        || trimmed.starts_with("0000")
        || !bytes.iter().enumerate().all(|(idx, byte)| match idx {
            4 | 7 => *byte == b'-',
            _ => byte.is_ascii_digit(),
        })
    {
        return None;
    }
    let year: i16 = trimmed[..4].parse().ok()?;
    let month: i8 = trimmed[5..7].parse().ok()?;
    let day: i8 = trimmed[8..10].parse().ok()?;
    Date::new(year, month, day).ok()
}

fn format_date_102(date: Date) -> String {
    format!("{:04}{:02}{:02}", date.year(), date.month(), date.day())
}

fn is_valid_country_code(raw: &str) -> bool {
    let bytes = raw.trim().as_bytes();
    bytes.len() == 2 && bytes.iter().all(u8::is_ascii_uppercase)
}

fn is_valid_currency_code(raw: &str) -> bool {
    let bytes = raw.trim().as_bytes();
    bytes.len() == 3 && bytes.iter().all(u8::is_ascii_uppercase)
}

fn is_valid_unit_code(raw: &str) -> bool {
    let bytes = raw.trim().as_bytes();
    (1..=MAX_UNIT_CODE_LEN).contains(&bytes.len()) && bytes.iter().all(u8::is_ascii_alphanumeric)
}

fn normalize_iban(raw: &str) -> String {
    raw.chars()
        .filter(|ch| !ch.is_ascii_whitespace())
        .collect::<String>()
        .to_ascii_uppercase()
}

fn valid_iban_mod97(raw: &str) -> bool {
    let compact = normalize_iban(raw);
    let bytes = compact.as_bytes();
    if !(15..=34).contains(&bytes.len()) {
        return false;
    }
    if !bytes[0].is_ascii_uppercase()
        || !bytes[1].is_ascii_uppercase()
        || !bytes[2].is_ascii_digit()
        || !bytes[3].is_ascii_digit()
        || !bytes[4..]
            .iter()
            .all(|byte| byte.is_ascii_uppercase() || byte.is_ascii_digit())
    {
        return false;
    }
    let mut remainder: u32 = 0;
    for &byte in bytes[4..].iter().chain(&bytes[..4]) {
        if byte.is_ascii_digit() {
            remainder = (remainder * 10 + u32::from(byte - b'0')) % 97;
        } else {
            let value = u32::from(byte - b'A' + 10);
            remainder = (remainder * 100 + value) % 97;
        }
    }
    remainder == 1
}

fn compute_line_net_cents(
    unit_price_cents: i64,
    quantity_milli: u64,
) -> Result<i64, EinvoiceError> {
    let abs_price = i128::from(unit_price_cents).unsigned_abs();
    let numerator = abs_price
        .checked_mul(u128::from(quantity_milli))
        .ok_or(EinvoiceError::ArithmeticOverflow)?;
    let rounded = numerator
        .checked_add(500)
        .ok_or(EinvoiceError::ArithmeticOverflow)?
        / 1_000;
    let abs_cents = i64::try_from(rounded).map_err(|_| EinvoiceError::ArithmeticOverflow)?;
    if unit_price_cents < 0 {
        abs_cents
            .checked_neg()
            .ok_or(EinvoiceError::ArithmeticOverflow)
    } else {
        Ok(abs_cents)
    }
}

fn non_empty_trimmed(opt: &Option<String>) -> Option<&str> {
    opt.as_deref().map(str::trim).filter(|s| !s.is_empty())
}

fn validate_party(party: &En16931Party, role: &'static str) -> Result<(), EinvoiceError> {
    if party.name.trim().is_empty() {
        return Err(EinvoiceError::EmptyPartyName { role });
    }
    if !is_valid_country_code(&party.country_code) {
        return Err(EinvoiceError::InvalidCountryCode {
            role,
            value: party.country_code.clone(),
        });
    }
    if let Some(vat_id) = non_empty_trimmed(&party.vat_id)
        && !is_valid_eu_vat_id(vat_id)
    {
        return Err(EinvoiceError::InvalidVatId {
            role,
            value: vat_id.to_owned(),
        });
    }
    Ok(())
}

fn is_valid_br_de_28_email(raw: &str) -> bool {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed.starts_with('.')
        || trimmed.ends_with('.')
        || trimmed
            .chars()
            .any(|ch| ch.is_whitespace() || ch.is_control())
    {
        return false;
    }
    let Some((local, domain)) = trimmed.split_once('@') else {
        return false;
    };
    !domain.contains('@')
        && local.len() >= 2
        && domain.len() >= 2
        && !local.ends_with('.')
        && !domain.starts_with('.')
}

fn has_min_phone_digits(raw: &str, min: usize) -> bool {
    raw.bytes().filter(u8::is_ascii_digit).count() >= min
}

/// Validates an invoice against EN 16931 and profile-specific rules and computes
/// exact grouped VAT totals satisfying BR-CO-10 through BR-CO-15.
pub fn validate_en16931(
    invoice: &En16931Invoice,
    profile: EinvoiceProfile,
) -> Result<En16931Totals, EinvoiceError> {
    let invoice_number = invoice.invoice_number.trim();
    if invoice_number.is_empty() || invoice_number.chars().count() > MAX_INVOICE_NUMBER_CHARS {
        return Err(EinvoiceError::InvalidInvoiceNumber);
    }

    let type_code = invoice.type_code.trim();
    if type_code != "380" && type_code != "381" {
        return Err(EinvoiceError::UnsupportedTypeCode(
            invoice.type_code.clone(),
        ));
    }

    if !is_valid_currency_code(&invoice.currency) {
        return Err(EinvoiceError::InvalidCurrency(invoice.currency.clone()));
    }

    let issue_date =
        parse_iso_date(&invoice.issue_date).ok_or_else(|| EinvoiceError::InvalidDate {
            field: "issue_date",
            value: invoice.issue_date.clone(),
        })?;
    let due_date = parse_iso_date(&invoice.due_date).ok_or_else(|| EinvoiceError::InvalidDate {
        field: "due_date",
        value: invoice.due_date.clone(),
    })?;
    if let Some(delivery_date) = non_empty_trimmed(&invoice.delivery_date)
        && parse_iso_date(delivery_date).is_none()
    {
        return Err(EinvoiceError::InvalidDate {
            field: "delivery_date",
            value: delivery_date.to_owned(),
        });
    }
    if type_code == "380" && due_date < issue_date {
        return Err(EinvoiceError::DueDateBeforeIssueDate {
            issue_date: invoice.issue_date.trim().to_owned(),
            due_date: invoice.due_date.trim().to_owned(),
        });
    }

    if profile == EinvoiceProfile::XRechnung30
        && non_empty_trimmed(&invoice.buyer_reference).is_none()
    {
        return Err(EinvoiceError::MissingBuyerReference);
    }

    validate_party(&invoice.seller, "seller")?;
    validate_party(&invoice.buyer, "buyer")?;

    if non_empty_trimmed(&invoice.seller.vat_id).is_none()
        && non_empty_trimmed(&invoice.seller.tax_number).is_none()
    {
        return Err(EinvoiceError::MissingSellerTaxIdentifier);
    }
    if invoice
        .seller
        .country_code
        .trim()
        .eq_ignore_ascii_case("AU")
        && let Some(tn) = non_empty_trimmed(&invoice.seller.tax_number)
    {
        let looks_like_abn = (tn.len() >= 3 && tn.as_bytes()[..3].eq_ignore_ascii_case(b"ABN"))
            || {
                let compact: String = tn.chars().filter(|&c| c != ' ' && c != '-').collect();
                compact.len() == 11 && compact.bytes().all(|b| b.is_ascii_digit())
            };
        if looks_like_abn && !is_valid_au_abn(tn) {
            return Err(EinvoiceError::InvalidSellerAbn(tn.to_owned()));
        }
    }
    if let Some(iban) = non_empty_trimmed(&invoice.seller.iban)
        && !valid_iban_mod97(iban)
    {
        return Err(EinvoiceError::InvalidSellerIban);
    }
    if let Some(bic) = non_empty_trimmed(&invoice.seller.bic)
        && super::sepa::validate_bic(bic).is_err()
    {
        return Err(EinvoiceError::InvalidSellerBic);
    }

    if profile == EinvoiceProfile::XRechnung30 {
        if non_empty_trimmed(&invoice.seller.iban).is_none()
            && non_empty_trimmed(&invoice.seller.account_number).is_none()
        {
            return Err(EinvoiceError::MissingPaymentInstructions);
        }
        for (role, party) in [("seller", &invoice.seller), ("buyer", &invoice.buyer)] {
            if party.city.trim().is_empty() {
                return Err(EinvoiceError::MissingPartyAddressField {
                    role,
                    field: "city",
                });
            }
            if party.postal_code.trim().is_empty() {
                return Err(EinvoiceError::MissingPartyAddressField {
                    role,
                    field: "postal_code",
                });
            }
        }
        if non_empty_trimmed(&invoice.seller.contact_name).is_none() {
            return Err(EinvoiceError::MissingSellerContact);
        }
        if !non_empty_trimmed(&invoice.seller.contact_phone)
            .is_some_and(|phone| has_min_phone_digits(phone, 3))
        {
            return Err(EinvoiceError::InvalidSellerContactPhone);
        }
        let effective_contact_email = non_empty_trimmed(&invoice.seller.contact_email)
            .or_else(|| non_empty_trimmed(&invoice.seller.email));
        if !effective_contact_email.is_some_and(is_valid_br_de_28_email) {
            return Err(EinvoiceError::InvalidSellerContactEmail);
        }
        if !non_empty_trimmed(&invoice.seller.email).is_some_and(is_valid_br_de_28_email) {
            return Err(EinvoiceError::MissingElectronicAddress { role: "seller" });
        }
        if !non_empty_trimmed(&invoice.buyer.email).is_some_and(is_valid_br_de_28_email) {
            return Err(EinvoiceError::MissingElectronicAddress { role: "buyer" });
        }
    } else {
        if let Some(email) = non_empty_trimmed(&invoice.seller.contact_email)
            && !is_valid_br_de_28_email(email)
        {
            return Err(EinvoiceError::InvalidSellerContactEmail);
        }
        for (role, party) in [("seller", &invoice.seller), ("buyer", &invoice.buyer)] {
            if let Some(email) = non_empty_trimmed(&party.email)
                && !is_valid_br_de_28_email(email)
            {
                return Err(EinvoiceError::InvalidEmail { role });
            }
        }
        if let Some(email) = non_empty_trimmed(&invoice.buyer.contact_email)
            && !is_valid_br_de_28_email(email)
        {
            return Err(EinvoiceError::InvalidEmail { role: "buyer" });
        }
    }

    if invoice.lines.is_empty() || invoice.lines.len() > MAX_LINE_ITEMS {
        return Err(EinvoiceError::InvalidLineCount(invoice.lines.len()));
    }

    let mut line_extension_total_cents: i64 = 0;
    let mut group_bases: BTreeMap<TaxRule, i64> = BTreeMap::new();
    let mut has_reverse_charge = false;

    for (idx, line) in invoice.lines.iter().enumerate() {
        if line.id.trim().is_empty() {
            return Err(EinvoiceError::EmptyLineId(idx));
        }
        if line.description.trim().is_empty() {
            return Err(EinvoiceError::EmptyLineDescription(idx));
        }
        if !is_valid_unit_code(&line.unit_code) {
            return Err(EinvoiceError::InvalidLineUnitCode {
                index: idx,
                value: line.unit_code.clone(),
            });
        }
        if line.quantity_milli == 0 {
            return Err(EinvoiceError::NonPositiveQuantity(idx));
        }
        if line.unit_price_cents < 0 {
            return Err(EinvoiceError::NegativeUnitPrice(idx));
        }
        if line.tax_rule == TaxRule::ReverseCharge13b {
            has_reverse_charge = true;
        }

        let line_net = compute_line_net_cents(line.unit_price_cents, line.quantity_milli)?;
        line_extension_total_cents = line_extension_total_cents
            .checked_add(line_net)
            .ok_or(EinvoiceError::ArithmeticOverflow)?;
        let entry = group_bases.entry(line.tax_rule).or_insert(0);
        *entry = entry
            .checked_add(line_net)
            .ok_or(EinvoiceError::ArithmeticOverflow)?;
    }

    if has_reverse_charge && non_empty_trimmed(&invoice.buyer.vat_id).is_none() {
        return Err(EinvoiceError::MissingBuyerVatIdForReverseCharge);
    }

    let mut tax_groups = Vec::with_capacity(group_bases.len());
    let mut basis_sum_cents: i64 = 0;
    let mut tax_total_cents: i64 = 0;

    for (tax_rule, basis_cents) in group_bases {
        let breakdown = compute_tax_breakdown(basis_cents, tax_rule);
        basis_sum_cents = basis_sum_cents
            .checked_add(breakdown.net_cents)
            .ok_or(EinvoiceError::ArithmeticOverflow)?;
        tax_total_cents = tax_total_cents
            .checked_add(breakdown.vat_cents)
            .ok_or(EinvoiceError::ArithmeticOverflow)?;
        let exemption_reason = if tax_rule == TaxRule::ReverseCharge13b {
            Some(
                reverse_charge_legal_notice(
                    &invoice.seller.country_code,
                    &invoice.buyer.country_code,
                )
                .0
                .to_owned(),
            )
        } else {
            breakdown.legal_notice_de.map(str::to_owned)
        };
        tax_groups.push(En16931TaxGroup {
            tax_rule,
            category_code: breakdown.en16931_category.to_owned(),
            rate_bps: breakdown.rate_bps,
            basis_cents: breakdown.net_cents,
            tax_cents: breakdown.vat_cents,
            exemption_reason_code: breakdown.exemption_reason_code.map(str::to_owned),
            exemption_reason,
        });
    }

    // Verify BR-CO-13 and BR-CO-15 invariants explicitly.
    if basis_sum_cents != line_extension_total_cents {
        return Err(EinvoiceError::ArithmeticOverflow);
    }
    let grand_total_cents = line_extension_total_cents
        .checked_add(tax_total_cents)
        .ok_or(EinvoiceError::ArithmeticOverflow)?;

    Ok(En16931Totals {
        line_extension_total_cents,
        tax_total_cents,
        grand_total_cents,
        tax_groups,
    })
}

fn write_text(
    writer: &mut Writer<Cursor<Vec<u8>>>,
    name: &str,
    value: &str,
) -> std::io::Result<()> {
    writer
        .create_element(name)
        .write_text_content(BytesText::new(value))?;
    Ok(())
}

fn write_date_102(
    writer: &mut Writer<Cursor<Vec<u8>>>,
    wrapper: &str,
    date: Date,
) -> std::io::Result<()> {
    let formatted = format_date_102(date);
    writer.create_element(wrapper).write_inner_content(|w| {
        w.create_element("udt:DateTimeString")
            .with_attribute(("format", "102"))
            .write_text_content(BytesText::new(&formatted))?;
        Ok(())
    })?;
    Ok(())
}

fn write_party(
    writer: &mut Writer<Cursor<Vec<u8>>>,
    wrapper: &str,
    party: &En16931Party,
    include_tax_number: bool,
) -> std::io::Result<()> {
    writer.create_element(wrapper).write_inner_content(|w| {
        write_text(w, "ram:Name", party.name.trim())?;
        if party.country_code.trim().eq_ignore_ascii_case("AU")
            && let Some(abn_digits) =
                non_empty_trimmed(&party.tax_number).and_then(normalize_au_abn)
        {
            w.create_element("ram:SpecifiedLegalOrganization")
                .write_inner_content(|org| {
                    org.create_element("ram:ID")
                        .with_attribute(("schemeID", "0151"))
                        .write_text_content(BytesText::new(&abn_digits))?;
                    Ok(())
                })?;
        }
        if include_tax_number {
            let contact_name = non_empty_trimmed(&party.contact_name);
            let contact_phone = non_empty_trimmed(&party.contact_phone);
            let contact_email =
                non_empty_trimmed(&party.contact_email).or_else(|| non_empty_trimmed(&party.email));
            if contact_name.is_some() || contact_phone.is_some() || contact_email.is_some() {
                w.create_element("ram:DefinedTradeContact")
                    .write_inner_content(|contact| {
                        if let Some(name) = contact_name {
                            write_text(contact, "ram:PersonName", name)?;
                        }
                        if let Some(phone) = contact_phone {
                            contact
                                .create_element("ram:TelephoneUniversalCommunication")
                                .write_inner_content(|tel| {
                                    write_text(tel, "ram:CompleteNumber", phone)
                                })?;
                        }
                        if let Some(email) = contact_email {
                            contact
                                .create_element("ram:EmailURIUniversalCommunication")
                                .write_inner_content(|em| write_text(em, "ram:URIID", email))?;
                        }
                        Ok(())
                    })?;
            }
        }
        w.create_element("ram:PostalTradeAddress")
            .write_inner_content(|addr| {
                let postal = party.postal_code.trim();
                if !postal.is_empty() {
                    write_text(addr, "ram:PostcodeCode", postal)?;
                }
                let street = party.street.trim();
                if !street.is_empty() {
                    write_text(addr, "ram:LineOne", street)?;
                }
                let city = party.city.trim();
                if !city.is_empty() {
                    write_text(addr, "ram:CityName", city)?;
                }
                write_text(addr, "ram:CountryID", party.country_code.trim())?;
                Ok(())
            })?;
        if let Some(email) = non_empty_trimmed(&party.email) {
            w.create_element("ram:URIUniversalCommunication")
                .write_inner_content(|comm| {
                    comm.create_element("ram:URIID")
                        .with_attribute(("schemeID", "EM"))
                        .write_text_content(BytesText::new(email))?;
                    Ok(())
                })?;
        }
        if let Some(vat_id) = non_empty_trimmed(&party.vat_id) {
            w.create_element("ram:SpecifiedTaxRegistration")
                .write_inner_content(|reg| {
                    reg.create_element("ram:ID")
                        .with_attribute(("schemeID", "VA"))
                        .write_text_content(BytesText::new(vat_id))?;
                    Ok(())
                })?;
        }
        if include_tax_number && let Some(tax_number) = non_empty_trimmed(&party.tax_number) {
            let formatted_tax = if party.country_code.trim().eq_ignore_ascii_case("AU")
                && let Some(formatted) = format_au_abn(tax_number)
            {
                format!("ABN {formatted}")
            } else {
                tax_number.to_owned()
            };
            w.create_element("ram:SpecifiedTaxRegistration")
                .write_inner_content(|reg| {
                    reg.create_element("ram:ID")
                        .with_attribute(("schemeID", "FC"))
                        .write_text_content(BytesText::new(&formatted_tax))?;
                    Ok(())
                })?;
        }
        Ok(())
    })?;
    Ok(())
}

fn write_line_item(
    writer: &mut Writer<Cursor<Vec<u8>>>,
    line: &En16931LineItem,
    line_net_cents: i64,
) -> std::io::Result<()> {
    let breakdown = compute_tax_breakdown(line_net_cents, line.tax_rule);
    let unit_code = line.unit_code.trim().to_ascii_uppercase();
    let unit_price = format_cents(line.unit_price_cents);
    let qty = format_quantity_milli(line.quantity_milli);
    let rate = format_rate_percent(breakdown.rate_bps);
    let line_total = format_cents(line_net_cents);

    writer
        .create_element("ram:IncludedSupplyChainTradeLineItem")
        .write_inner_content(|w| {
            w.create_element("ram:AssociatedDocumentLineDocument")
                .write_inner_content(|doc| write_text(doc, "ram:LineID", line.id.trim()))?;
            w.create_element("ram:SpecifiedTradeProduct")
                .write_inner_content(|prod| {
                    write_text(prod, "ram:Name", line.description.trim())
                })?;
            w.create_element("ram:SpecifiedLineTradeAgreement")
                .write_inner_content(|ag| {
                    ag.create_element("ram:NetPriceProductTradePrice")
                        .write_inner_content(|price| {
                            write_text(price, "ram:ChargeAmount", &unit_price)
                        })?;
                    Ok(())
                })?;
            w.create_element("ram:SpecifiedLineTradeDelivery")
                .write_inner_content(|del| {
                    del.create_element("ram:BilledQuantity")
                        .with_attribute(("unitCode", unit_code.as_str()))
                        .write_text_content(BytesText::new(&qty))?;
                    Ok(())
                })?;
            w.create_element("ram:SpecifiedLineTradeSettlement")
                .write_inner_content(|set| {
                    set.create_element("ram:ApplicableTradeTax")
                        .write_inner_content(|tax| {
                            write_text(tax, "ram:TypeCode", "VAT")?;
                            write_text(tax, "ram:CategoryCode", breakdown.en16931_category)?;
                            write_text(tax, "ram:RateApplicablePercent", &rate)
                        })?;
                    set.create_element("ram:SpecifiedTradeSettlementLineMonetarySummation")
                        .write_inner_content(|sum| {
                            write_text(sum, "ram:LineTotalAmount", &line_total)
                        })?;
                    Ok(())
                })?;
            Ok(())
        })?;
    Ok(())
}

/// Validates an invoice and renders a UN/CEFACT `rsm:CrossIndustryInvoice` XML document
/// conforming to ZUGFeRD EN 16931 or XRechnung 3.0.
pub fn render_cii_xml(
    invoice: &En16931Invoice,
    profile: EinvoiceProfile,
) -> Result<String, EinvoiceError> {
    let totals = validate_en16931(invoice, profile)?;
    let issue_date =
        parse_iso_date(&invoice.issue_date).ok_or_else(|| EinvoiceError::InvalidDate {
            field: "issue_date",
            value: invoice.issue_date.clone(),
        })?;
    let due_date = parse_iso_date(&invoice.due_date).ok_or_else(|| EinvoiceError::InvalidDate {
        field: "due_date",
        value: invoice.due_date.clone(),
    })?;
    let delivery_date = match non_empty_trimmed(&invoice.delivery_date) {
        Some(raw) => parse_iso_date(raw).ok_or_else(|| EinvoiceError::InvalidDate {
            field: "delivery_date",
            value: raw.to_owned(),
        })?,
        None => issue_date,
    };

    let mut line_nets = Vec::with_capacity(invoice.lines.len());
    for line in &invoice.lines {
        line_nets.push(compute_line_net_cents(
            line.unit_price_cents,
            line.quantity_milli,
        )?);
    }

    let currency = invoice.currency.trim();
    let guideline = match profile {
        EinvoiceProfile::ZugferdEn16931 => GUIDELINE_EN16931,
        EinvoiceProfile::XRechnung30 => GUIDELINE_XRECHNUNG_30,
    };

    let seller_bic = match non_empty_trimmed(&invoice.seller.bic) {
        Some(bic) => {
            Some(super::sepa::validate_bic(bic).map_err(|_| EinvoiceError::InvalidSellerBic)?)
        }
        None => None,
    };

    let ctx = CiiRenderContext {
        invoice,
        profile,
        totals: &totals,
        issue_date,
        due_date,
        delivery_date,
        line_nets: &line_nets,
        currency,
        guideline,
        seller_bic: seller_bic.as_deref(),
    };
    let mut writer = Writer::new_with_indent(Cursor::new(Vec::new()), ' ', 2);
    write_cii_document(&mut writer, &ctx)
        .map_err(|err| EinvoiceError::XmlWrite(err.to_string()))?;

    String::from_utf8(writer.into_inner().into_inner())
        .map_err(|err| EinvoiceError::XmlWrite(err.to_string()))
}

struct CiiRenderContext<'a> {
    invoice: &'a En16931Invoice,
    profile: EinvoiceProfile,
    totals: &'a En16931Totals,
    issue_date: Date,
    due_date: Date,
    delivery_date: Date,
    line_nets: &'a [i64],
    currency: &'a str,
    guideline: &'a str,
    seller_bic: Option<&'a str>,
}

fn write_cii_document(
    writer: &mut Writer<Cursor<Vec<u8>>>,
    ctx: &CiiRenderContext<'_>,
) -> std::io::Result<()> {
    let invoice = ctx.invoice;
    let profile = ctx.profile;
    let totals = ctx.totals;
    let issue_date = ctx.issue_date;
    let due_date = ctx.due_date;
    let delivery_date = ctx.delivery_date;
    let line_nets = ctx.line_nets;
    let currency = ctx.currency;
    let guideline = ctx.guideline;
    writer.write_event(Event::Decl(BytesDecl::new("1.0", Some("UTF-8"), None)))?;
    writer
        .create_element("rsm:CrossIndustryInvoice")
        .with_attribute((
            "xmlns:rsm",
            "urn:un:unece:uncefact:data:standard:CrossIndustryInvoice:100",
        ))
        .with_attribute((
            "xmlns:qdt",
            "urn:un:unece:uncefact:data:standard:QualifiedDataType:100",
        ))
        .with_attribute((
            "xmlns:ram",
            "urn:un:unece:uncefact:data:standard:ReusableAggregateBusinessInformationEntity:100",
        ))
        .with_attribute((
            "xmlns:udt",
            "urn:un:unece:uncefact:data:standard:UnqualifiedDataType:100",
        ))
        .write_inner_content(|root| {
            root.create_element("rsm:ExchangedDocumentContext")
                .write_inner_content(|ctx| {
                    if profile == EinvoiceProfile::XRechnung30 {
                        ctx.create_element("ram:BusinessProcessSpecifiedDocumentContextParameter")
                            .write_inner_content(|bp| {
                                write_text(bp, "ram:ID", PEPPOL_BUSINESS_PROCESS)
                            })?;
                    }
                    ctx.create_element("ram:GuidelineSpecifiedDocumentContextParameter")
                        .write_inner_content(|gl| write_text(gl, "ram:ID", guideline))?;
                    Ok(())
                })?;

            root.create_element("rsm:ExchangedDocument")
                .write_inner_content(|doc| {
                    write_text(doc, "ram:ID", invoice.invoice_number.trim())?;
                    write_text(doc, "ram:TypeCode", invoice.type_code.trim())?;
                    write_date_102(doc, "ram:IssueDateTime", issue_date)?;
                    if let Some(notes) = non_empty_trimmed(&invoice.notes) {
                        doc.create_element("ram:IncludedNote")
                            .write_inner_content(|note| write_text(note, "ram:Content", notes))?;
                    }
                    Ok(())
                })?;

            root.create_element("rsm:SupplyChainTradeTransaction")
                .write_inner_content(|tx| {
                    for (line, &line_net) in invoice.lines.iter().zip(line_nets) {
                        write_line_item(tx, line, line_net)?;
                    }

                    tx.create_element("ram:ApplicableHeaderTradeAgreement")
                        .write_inner_content(|ag| {
                            if let Some(buyer_ref) = non_empty_trimmed(&invoice.buyer_reference) {
                                write_text(ag, "ram:BuyerReference", buyer_ref)?;
                            }
                            write_party(ag, "ram:SellerTradeParty", &invoice.seller, true)?;
                            write_party(ag, "ram:BuyerTradeParty", &invoice.buyer, false)?;
                            Ok(())
                        })?;

                    tx.create_element("ram:ApplicableHeaderTradeDelivery")
                        .write_inner_content(|del| {
                            del.create_element("ram:ActualDeliverySupplyChainEvent")
                                .write_inner_content(|ev| {
                                    write_date_102(ev, "ram:OccurrenceDateTime", delivery_date)
                                })?;
                            Ok(())
                        })?;

                    tx.create_element("ram:ApplicableHeaderTradeSettlement")
                        .write_inner_content(|set| {
                            write_text(set, "ram:InvoiceCurrencyCode", currency)?;
                            if let Some(iban) = non_empty_trimmed(&invoice.seller.iban) {
                                let compact_iban = normalize_iban(iban);
                                set.create_element("ram:SpecifiedTradeSettlementPaymentMeans")
                                    .write_inner_content(|pm| {
                                        write_text(pm, "ram:TypeCode", "58")?;
                                        pm.create_element("ram:PayeePartyCreditorFinancialAccount")
                                            .write_inner_content(|acc| {
                                                write_text(acc, "ram:IBANID", &compact_iban)
                                            })?;
                                        if let Some(bic) = ctx.seller_bic {
                                            pm.create_element(
                                                "ram:PayeeSpecifiedCreditorFinancialInstitution",
                                            )
                                            .write_inner_content(|inst| {
                                                write_text(inst, "ram:BICID", bic)
                                            })?;
                                        }
                                        Ok(())
                                    })?;
                            } else if let Some(account_number) =
                                non_empty_trimmed(&invoice.seller.account_number)
                            {
                                set.create_element("ram:SpecifiedTradeSettlementPaymentMeans")
                                    .write_inner_content(|pm| {
                                        write_text(pm, "ram:TypeCode", "30")?;
                                        pm.create_element("ram:PayeePartyCreditorFinancialAccount")
                                            .write_inner_content(|acc| {
                                                write_text(acc, "ram:ProprietaryID", account_number)
                                            })?;
                                        if let Some(bic) = ctx.seller_bic {
                                            pm.create_element(
                                                "ram:PayeeSpecifiedCreditorFinancialInstitution",
                                            )
                                            .write_inner_content(|inst| {
                                                write_text(inst, "ram:BICID", bic)
                                            })?;
                                        }
                                        Ok(())
                                    })?;
                            }

                            for group in &totals.tax_groups {
                                let tax_amt = format_cents(group.tax_cents);
                                let basis_amt = format_cents(group.basis_cents);
                                let rate = format_rate_percent(group.rate_bps);
                                set.create_element("ram:ApplicableTradeTax")
                                    .write_inner_content(|tax| {
                                        write_text(tax, "ram:CalculatedAmount", &tax_amt)?;
                                        write_text(tax, "ram:TypeCode", "VAT")?;
                                        if let Some(reason) = &group.exemption_reason {
                                            write_text(tax, "ram:ExemptionReason", reason)?;
                                        }
                                        write_text(tax, "ram:BasisAmount", &basis_amt)?;
                                        write_text(tax, "ram:CategoryCode", &group.category_code)?;
                                        if let Some(code) = &group.exemption_reason_code {
                                            write_text(tax, "ram:ExemptionReasonCode", code)?;
                                        }
                                        write_text(tax, "ram:RateApplicablePercent", &rate)
                                    })?;
                            }

                            set.create_element("ram:SpecifiedTradePaymentTerms")
                                .write_inner_content(|terms| {
                                    if let Some(desc) = non_empty_trimmed(&invoice.payment_terms) {
                                        write_text(terms, "ram:Description", desc)?;
                                    }
                                    write_date_102(terms, "ram:DueDateDateTime", due_date)
                                })?;

                            let line_total = format_cents(totals.line_extension_total_cents);
                            let tax_total = format_cents(totals.tax_total_cents);
                            let grand_total = format_cents(totals.grand_total_cents);
                            set.create_element(
                                "ram:SpecifiedTradeSettlementHeaderMonetarySummation",
                            )
                            .write_inner_content(|sum| {
                                write_text(sum, "ram:LineTotalAmount", &line_total)?;
                                write_text(sum, "ram:TaxBasisTotalAmount", &line_total)?;
                                sum.create_element("ram:TaxTotalAmount")
                                    .with_attribute(("currencyID", currency))
                                    .write_text_content(BytesText::new(&tax_total))?;
                                write_text(sum, "ram:GrandTotalAmount", &grand_total)?;
                                write_text(sum, "ram:DuePayableAmount", &grand_total)
                            })?;
                            Ok(())
                        })?;
                    Ok(())
                })?;
            Ok(())
        })?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use quick_xml::reader::Reader;

    fn sample_seller() -> En16931Party {
        En16931Party {
            name: "Luminovia Training & Consulting GmbH".to_owned(),
            street: "Musterstraße 12".to_owned(),
            postal_code: "10115".to_owned(),
            city: "Berlin".to_owned(),
            country_code: "DE".to_owned(),
            vat_id: Some("DE123456789".to_owned()),
            tax_number: Some("27/123/45678".to_owned()),
            iban: Some("DE89 3704 0044 0532 0130 00".to_owned()),
            bic: Some("COBADEFFXXX".to_owned()),
            email: Some("billing@luminovia.example".to_owned()),
            contact_name: Some("Billing Team".to_owned()),
            contact_phone: Some("+49 30 123456".to_owned()),
            contact_email: Some("billing@luminovia.example".to_owned()),
            account_number: None,
        }
    }

    fn sample_buyer() -> En16931Party {
        En16931Party {
            name: "Acme \"Alpha\" <Beta> & 'Gamma' AG".to_owned(),
            street: "Bahnhofstrasse 1".to_owned(),
            postal_code: "8001".to_owned(),
            city: "Zürich".to_owned(),
            country_code: "CH".to_owned(),
            vat_id: None,
            tax_number: None,
            iban: None,
            bic: None,
            email: Some("ap@acme.example".to_owned()),
            contact_name: None,
            contact_phone: None,
            contact_email: None,
            account_number: None,
        }
    }

    fn sample_invoice() -> En16931Invoice {
        En16931Invoice {
            invoice_number: "RE-2026-0001".to_owned(),
            type_code: "380".to_owned(),
            issue_date: "2026-12-25".to_owned(),
            due_date: "2027-01-08".to_owned(),
            delivery_date: None,
            currency: "EUR".to_owned(),
            buyer_reference: Some("991-12345-67".to_owned()),
            seller: sample_seller(),
            buyer: sample_buyer(),
            lines: vec![
                En16931LineItem {
                    id: "1".to_owned(),
                    description: "Coaching & Workshop <Q1> \"Team\"".to_owned(),
                    quantity_milli: 2_000,
                    unit_code: "DAY".to_owned(),
                    unit_price_cents: 100_000,
                    tax_rule: TaxRule::Standard19,
                },
                En16931LineItem {
                    id: "2".to_owned(),
                    description: "Handbuch".to_owned(),
                    quantity_milli: 3_000,
                    unit_code: "C62".to_owned(),
                    unit_price_cents: 1_500,
                    tax_rule: TaxRule::Reduced7,
                },
            ],
            payment_terms: Some("Zahlbar innerhalb von 14 Tagen.".to_owned()),
            notes: Some("Hinweis: <Test> & \"Quote\" 'Single'".to_owned()),
        }
    }

    fn collect_xml_elements(xml: &str) -> Result<Vec<(String, String)>, String> {
        let mut reader = Reader::from_str(xml);
        let mut stack: Vec<String> = Vec::new();
        let mut values: Vec<(String, String)> = Vec::new();
        let mut current_text = String::new();

        loop {
            match reader.read_event().map_err(|e| e.to_string())? {
                Event::Start(start) => {
                    stack.push(start.name().as_ref().to_owned());
                    current_text.clear();
                }
                Event::Empty(empty) => {
                    let path = if stack.is_empty() {
                        empty.name().as_ref().to_owned()
                    } else {
                        format!("{}/{}", stack.join("/"), empty.name().as_ref())
                    };
                    values.push((path, String::new()));
                }
                Event::Text(text) => {
                    current_text.push_str(text.as_ref());
                }
                Event::GeneralRef(entity) => {
                    let decoded = match entity.as_ref() {
                        "lt" => "<",
                        "gt" => ">",
                        "amp" => "&",
                        "quot" => "\"",
                        "apos" => "'",
                        other => return Err(format!("unexpected entity: {other}")),
                    };
                    current_text.push_str(decoded);
                }
                Event::End(end) => {
                    let path = stack.join("/");
                    let trimmed = current_text.trim().to_owned();
                    if !trimmed.is_empty() {
                        values.push((path, trimmed));
                    }
                    let popped = stack.pop().unwrap_or_default();
                    if popped != end.name().as_ref() {
                        return Err(format!(
                            "mismatched end tag {popped} vs {}",
                            end.name().as_ref()
                        ));
                    }
                    current_text.clear();
                }
                Event::Eof => break,
                _ => {}
            }
        }
        Ok(values)
    }

    fn direct_children_of(xml: &str, target_tag: &str) -> Result<Vec<String>, String> {
        let mut reader = Reader::from_str(xml);
        let mut stack: Vec<String> = Vec::new();
        let mut children: Vec<String> = Vec::new();
        loop {
            match reader.read_event().map_err(|e| e.to_string())? {
                Event::Start(start) => {
                    let name = start.name().as_ref().to_owned();
                    if stack.last().map(String::as_str) == Some(target_tag) {
                        children.push(name.clone());
                    }
                    stack.push(name);
                }
                Event::Empty(empty) => {
                    if stack.last().map(String::as_str) == Some(target_tag) {
                        children.push(empty.name().as_ref().to_owned());
                    }
                }
                Event::End(_) => {
                    stack.pop();
                }
                Event::Eof => break,
                _ => {}
            }
        }
        Ok(children)
    }

    fn sample_au_to_de_invoice() -> En16931Invoice {
        En16931Invoice {
            invoice_number: "AU-2026-0001".to_owned(),
            type_code: "380".to_owned(),
            issue_date: "2026-12-25".to_owned(),
            due_date: "2027-01-08".to_owned(),
            delivery_date: Some("2026-12-22".to_owned()),
            currency: "EUR".to_owned(),
            buyer_reference: Some("DE-B2B-REF-01".to_owned()),
            seller: En16931Party {
                name: "Luminovia Training & Consulting".to_owned(),
                street: "123 George St".to_owned(),
                postal_code: "2000".to_owned(),
                city: "Sydney".to_owned(),
                country_code: "AU".to_owned(),
                vat_id: None,
                tax_number: Some("51 824 753 556".to_owned()),
                iban: Some("BE68 5390 0754 7034".to_owned()),
                bic: Some("TRWIBEB1XXX".to_owned()),
                email: Some("billing@luminovia.example".to_owned()),
                contact_name: Some("Finance Desk".to_owned()),
                contact_phone: Some("+61 2 9000 0000".to_owned()),
                contact_email: Some("contact@luminovia.example".to_owned()),
                account_number: None,
            },
            buyer: En16931Party {
                name: "Beispiel GmbH".to_owned(),
                street: "Hauptstraße 1".to_owned(),
                postal_code: "80331".to_owned(),
                city: "München".to_owned(),
                country_code: "DE".to_owned(),
                vat_id: Some("DE123456789".to_owned()),
                tax_number: None,
                iban: None,
                bic: None,
                email: Some("ap@beispiel.example".to_owned()),
                contact_name: None,
                contact_phone: None,
                contact_email: None,
                account_number: None,
            },
            lines: vec![En16931LineItem {
                id: "1".to_owned(),
                description: "Online-Workshop & Beratung".to_owned(),
                quantity_milli: 1_000,
                unit_code: "C62".to_owned(),
                unit_price_cents: 200_000,
                tax_rule: TaxRule::ReverseCharge13b,
            }],
            payment_terms: Some("Payable within 14 days.".to_owned()),
            notes: None,
        }
    }

    #[test]
    fn formats_cents_and_quantities_exactly() {
        assert_eq!(format_cents(0), "0.00");
        assert_eq!(format_cents(5), "0.05");
        assert_eq!(format_cents(12_345), "123.45");
        assert_eq!(format_cents(-1_230), "-12.30");
        assert_eq!(format_cents(i64::MIN), "-92233720368547758.08");
        assert_eq!(format_quantity_milli(1_000), "1.000");
        assert_eq!(format_quantity_milli(1_500), "1.500");
        assert_eq!(format_quantity_milli(250), "0.250");
    }

    #[test]
    fn renders_and_round_trips_mixed_tax_xrechnung_with_escaping() -> Result<(), String> {
        let invoice = sample_invoice();
        let totals =
            validate_en16931(&invoice, EinvoiceProfile::XRechnung30).map_err(|e| e.to_string())?;
        // 2 * 1000.00 = 2000.00 (VAT 19% = 380.00)
        // 3 * 15.00 = 45.00 (VAT 7% = 3.15)
        assert_eq!(totals.line_extension_total_cents, 204_500);
        assert_eq!(totals.tax_total_cents, 38_315);
        assert_eq!(totals.grand_total_cents, 242_815);
        assert_eq!(totals.tax_groups.len(), 2);

        let xml =
            render_cii_xml(&invoice, EinvoiceProfile::XRechnung30).map_err(|e| e.to_string())?;
        assert!(
            xml.starts_with(
                "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<rsm:CrossIndustryInvoice"
            )
        );
        assert!(!xml.contains("xmlns:xs"));
        assert!(!xml.contains("/>"));
        let parsed = collect_xml_elements(&xml)?;

        let find_val = |suffix: &str| -> Option<String> {
            parsed
                .iter()
                .find(|(path, _)| path.ends_with(suffix))
                .map(|(_, val)| val.clone())
        };

        assert_eq!(
            find_val("ram:GuidelineSpecifiedDocumentContextParameter/ram:ID").as_deref(),
            Some(GUIDELINE_XRECHNUNG_30)
        );
        assert_eq!(
            find_val("ram:BuyerReference").as_deref(),
            Some("991-12345-67")
        );
        assert_eq!(
            find_val("ram:BuyerTradeParty/ram:Name").as_deref(),
            Some("Acme \"Alpha\" <Beta> & 'Gamma' AG")
        );
        assert_eq!(
            find_val("ram:SpecifiedTradeProduct/ram:Name").as_deref(),
            Some("Coaching & Workshop <Q1> \"Team\"")
        );
        assert_eq!(
            find_val("ram:IncludedNote/ram:Content").as_deref(),
            Some("Hinweis: <Test> & \"Quote\" 'Single'")
        );
        assert_eq!(
            find_val(
                "ram:ActualDeliverySupplyChainEvent/ram:OccurrenceDateTime/udt:DateTimeString"
            )
            .as_deref(),
            Some("20261225")
        );
        assert_eq!(
            find_val("ram:PayeePartyCreditorFinancialAccount/ram:IBANID").as_deref(),
            Some("DE89370400440532013000")
        );
        assert_eq!(
            find_val("ram:SpecifiedTradeSettlementPaymentMeans/ram:TypeCode").as_deref(),
            Some("58")
        );
        assert_eq!(
            find_val("ram:SpecifiedTradeSettlementHeaderMonetarySummation/ram:GrandTotalAmount")
                .as_deref(),
            Some("2428.15")
        );
        Ok(())
    }

    #[test]
    fn renders_zugferd_with_education_exemption_and_reverse_charge() -> Result<(), String> {
        let mut invoice = sample_invoice();
        invoice.buyer_reference = None;
        invoice.buyer.country_code = "AT".to_owned();
        invoice.buyer.vat_id = Some("ATU12345678".to_owned());
        invoice.lines = vec![
            En16931LineItem {
                id: "1".to_owned(),
                description: "Zertifizierter Lehrgang".to_owned(),
                quantity_milli: 1_000,
                unit_code: "C62".to_owned(),
                unit_price_cents: 150_000,
                tax_rule: TaxRule::EducationExempt4_21,
            },
            En16931LineItem {
                id: "2".to_owned(),
                description: "IT-Beratung EU".to_owned(),
                quantity_milli: 4_500,
                unit_code: "HUR".to_owned(),
                unit_price_cents: 12_000,
                tax_rule: TaxRule::ReverseCharge13b,
            },
        ];

        let xml =
            render_cii_xml(&invoice, EinvoiceProfile::ZugferdEn16931).map_err(|e| e.to_string())?;
        assert!(!xml.contains("/>"));
        let parsed = collect_xml_elements(&xml)?;
        assert!(parsed.iter().any(|(path, val)| {
            path.ends_with("ram:GuidelineSpecifiedDocumentContextParameter/ram:ID")
                && val == GUIDELINE_EN16931
        }));
        assert!(parsed.iter().any(|(path, val)| {
            path.ends_with("ram:ApplicableTradeTax/ram:ExemptionReasonCode")
                && val == "VATEX-EU-132-1I"
        }));
        assert!(parsed.iter().any(|(path, val)| {
            path.ends_with("ram:ApplicableTradeTax/ram:ExemptionReasonCode") && val == "VATEX-EU-AE"
        }));
        assert!(parsed.iter().any(|(path, val)| {
            path.ends_with("ram:ApplicableTradeTax/ram:CategoryCode") && val == "AE"
        }));
        assert!(parsed.iter().any(|(path, val)| {
            path.ends_with("ram:ApplicableTradeTax/ram:CategoryCode") && val == "E"
        }));
        Ok(())
    }

    #[test]
    fn renders_au_sole_trader_to_de_b2b_for_xrechnung_and_zugferd_with_iban_and_account_number()
    -> Result<(), String> {
        let iban_inv = sample_au_to_de_invoice();
        for profile in [
            EinvoiceProfile::XRechnung30,
            EinvoiceProfile::ZugferdEn16931,
        ] {
            let xml = render_cii_xml(&iban_inv, profile).map_err(|e| e.to_string())?;
            assert!(xml.starts_with(
                "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<rsm:CrossIndustryInvoice"
            ));
            assert!(!xml.contains("xmlns:xs"));
            assert!(!xml.contains("/>"));

            let seller_order = direct_children_of(&xml, "ram:SellerTradeParty")?;
            assert_eq!(
                seller_order,
                vec![
                    "ram:Name",
                    "ram:SpecifiedLegalOrganization",
                    "ram:DefinedTradeContact",
                    "ram:PostalTradeAddress",
                    "ram:URIUniversalCommunication",
                    "ram:SpecifiedTaxRegistration",
                ]
            );
            let seller_section_end = xml
                .find("</ram:SellerTradeParty>")
                .ok_or_else(|| "missing SellerTradeParty end".to_owned())?;
            let seller_section = &xml[..seller_section_end];
            assert!(seller_section.contains("schemeID=\"0151\">51824753556"));
            assert!(seller_section.contains("schemeID=\"FC\">ABN 51 824 753 556"));
            assert!(!seller_section.contains("schemeID=\"VA\""));

            let buyer_section = &xml[seller_section_end..];
            assert!(buyer_section.contains("schemeID=\"VA\">DE123456789"));

            assert!(xml.contains("§ 13b Abs. 2 Nr. 1"));
            assert!(xml.contains("Section 38-190(1) GST Act 1999"));
            assert!(xml.contains("<ram:ActualDeliverySupplyChainEvent>"));
            assert!(
                xml.contains("<udt:DateTimeString format=\"102\">20261222</udt:DateTimeString>")
            );
            assert!(xml.contains("<ram:TypeCode>58</ram:TypeCode>"));
            assert!(xml.contains("<ram:IBANID>BE68539007547034</ram:IBANID>"));
        }

        let mut proprietary_inv = sample_au_to_de_invoice();
        proprietary_inv.seller.iban = None;
        proprietary_inv.seller.bic = None;
        proprietary_inv.seller.account_number = Some("062-000 12345678".to_owned());
        proprietary_inv.delivery_date = None;
        for profile in [
            EinvoiceProfile::XRechnung30,
            EinvoiceProfile::ZugferdEn16931,
        ] {
            let xml = render_cii_xml(&proprietary_inv, profile).map_err(|e| e.to_string())?;
            assert!(!xml.contains("/>"));
            assert!(xml.contains("<ram:TypeCode>30</ram:TypeCode>"));
            assert!(xml.contains("<ram:ProprietaryID>062-000 12345678</ram:ProprietaryID>"));
            assert!(
                xml.contains("<udt:DateTimeString format=\"102\">20261225</udt:DateTimeString>")
            );
        }

        // ZUGFeRD omits DefinedTradeContact completely when seller has no contact fields.
        let mut bare_zf = sample_au_to_de_invoice();
        bare_zf.seller.contact_name = None;
        bare_zf.seller.contact_phone = None;
        bare_zf.seller.contact_email = None;
        bare_zf.seller.email = None;
        let bare_xml =
            render_cii_xml(&bare_zf, EinvoiceProfile::ZugferdEn16931).map_err(|e| e.to_string())?;
        assert!(!bare_xml.contains("DefinedTradeContact"));
        assert!(!bare_xml.contains("/>"));
        Ok(())
    }

    #[test]
    fn groups_vat_calculation_at_category_level() -> Result<(), EinvoiceError> {
        let mut invoice = sample_invoice();
        // Each line is 50 cents -> 9.5 cents individually, but grouped net is 100 cents -> 19 cents VAT.
        invoice.lines = vec![
            En16931LineItem {
                id: "1".to_owned(),
                description: "A".to_owned(),
                quantity_milli: 1_000,
                unit_code: "C62".to_owned(),
                unit_price_cents: 50,
                tax_rule: TaxRule::Standard19,
            },
            En16931LineItem {
                id: "2".to_owned(),
                description: "B".to_owned(),
                quantity_milli: 1_000,
                unit_code: "C62".to_owned(),
                unit_price_cents: 50,
                tax_rule: TaxRule::Standard19,
            },
        ];
        let totals = validate_en16931(&invoice, EinvoiceProfile::ZugferdEn16931)?;
        assert_eq!(totals.line_extension_total_cents, 100);
        assert_eq!(totals.tax_total_cents, 19);
        assert_eq!(totals.grand_total_cents, 119);
        Ok(())
    }

    #[test]
    fn rejects_invalid_invoices_with_specific_errors() {
        let base = sample_invoice();

        let mut bad_num = base.clone();
        bad_num.invoice_number = "   ".to_owned();
        assert_eq!(
            validate_en16931(&bad_num, EinvoiceProfile::ZugferdEn16931),
            Err(EinvoiceError::InvalidInvoiceNumber)
        );

        let mut long_num = base.clone();
        long_num.invoice_number = "A".repeat(81);
        assert_eq!(
            validate_en16931(&long_num, EinvoiceProfile::ZugferdEn16931),
            Err(EinvoiceError::InvalidInvoiceNumber)
        );

        let mut bad_type = base.clone();
        bad_type.type_code = "999".to_owned();
        assert!(matches!(
            validate_en16931(&bad_type, EinvoiceProfile::ZugferdEn16931),
            Err(EinvoiceError::UnsupportedTypeCode(_))
        ));

        let mut bad_currency = base.clone();
        bad_currency.currency = "eur".to_owned();
        assert!(matches!(
            validate_en16931(&bad_currency, EinvoiceProfile::ZugferdEn16931),
            Err(EinvoiceError::InvalidCurrency(_))
        ));

        let mut bad_date = base.clone();
        bad_date.issue_date = "2026-02-29".to_owned();
        assert!(matches!(
            validate_en16931(&bad_date, EinvoiceProfile::ZugferdEn16931),
            Err(EinvoiceError::InvalidDate {
                field: "issue_date",
                ..
            })
        ));

        let mut bad_delivery = base.clone();
        bad_delivery.delivery_date = Some("2026-02-29".to_owned());
        assert!(matches!(
            validate_en16931(&bad_delivery, EinvoiceProfile::ZugferdEn16931),
            Err(EinvoiceError::InvalidDate {
                field: "delivery_date",
                ..
            })
        ));

        let mut due_before = base.clone();
        due_before.due_date = "2026-12-24".to_owned();
        assert!(matches!(
            validate_en16931(&due_before, EinvoiceProfile::ZugferdEn16931),
            Err(EinvoiceError::DueDateBeforeIssueDate { .. })
        ));

        // Credit notes ("381") allow due_date < issue_date.
        let mut credit_note = base.clone();
        credit_note.type_code = "381".to_owned();
        credit_note.due_date = "2026-12-01".to_owned();
        assert!(validate_en16931(&credit_note, EinvoiceProfile::ZugferdEn16931).is_ok());

        let mut missing_ref = base.clone();
        missing_ref.buyer_reference = None;
        assert_eq!(
            validate_en16931(&missing_ref, EinvoiceProfile::XRechnung30),
            Err(EinvoiceError::MissingBuyerReference)
        );
        assert!(validate_en16931(&missing_ref, EinvoiceProfile::ZugferdEn16931).is_ok());

        let mut bad_seller_name = base.clone();
        bad_seller_name.seller.name = "".to_owned();
        assert_eq!(
            validate_en16931(&bad_seller_name, EinvoiceProfile::ZugferdEn16931),
            Err(EinvoiceError::EmptyPartyName { role: "seller" })
        );

        let mut bad_country = base.clone();
        bad_country.buyer.country_code = "de".to_owned();
        assert!(matches!(
            validate_en16931(&bad_country, EinvoiceProfile::ZugferdEn16931),
            Err(EinvoiceError::InvalidCountryCode { role: "buyer", .. })
        ));

        let mut no_tax_id = base.clone();
        no_tax_id.seller.vat_id = None;
        no_tax_id.seller.tax_number = None;
        assert_eq!(
            validate_en16931(&no_tax_id, EinvoiceProfile::ZugferdEn16931),
            Err(EinvoiceError::MissingSellerTaxIdentifier)
        );

        let mut bad_abn = sample_au_to_de_invoice();
        bad_abn.seller.tax_number = Some("51 824 753 557".to_owned());
        assert!(matches!(
            validate_en16931(&bad_abn, EinvoiceProfile::ZugferdEn16931),
            Err(EinvoiceError::InvalidSellerAbn(_))
        ));
        bad_abn.seller.tax_number = Some("ABN 123".to_owned());
        assert!(matches!(
            validate_en16931(&bad_abn, EinvoiceProfile::XRechnung30),
            Err(EinvoiceError::InvalidSellerAbn(_))
        ));

        let mut bad_iban = base.clone();
        bad_iban.seller.iban = Some("DE89370400440532013001".to_owned());
        assert_eq!(
            validate_en16931(&bad_iban, EinvoiceProfile::ZugferdEn16931),
            Err(EinvoiceError::InvalidSellerIban)
        );

        // KoSIT 3.0.2 XRechnung rules: BR-DE-1, BR-DE-2..9, BR-DE-27, BR-DE-28, R010/R020.
        let mut no_payment = base.clone();
        no_payment.seller.iban = None;
        no_payment.seller.account_number = None;
        assert_eq!(
            validate_en16931(&no_payment, EinvoiceProfile::XRechnung30),
            Err(EinvoiceError::MissingPaymentInstructions)
        );

        let mut no_seller_city = base.clone();
        no_seller_city.seller.city = " ".to_owned();
        assert_eq!(
            validate_en16931(&no_seller_city, EinvoiceProfile::XRechnung30),
            Err(EinvoiceError::MissingPartyAddressField {
                role: "seller",
                field: "city",
            })
        );

        let mut no_seller_zip = base.clone();
        no_seller_zip.seller.postal_code = "".to_owned();
        assert_eq!(
            validate_en16931(&no_seller_zip, EinvoiceProfile::XRechnung30),
            Err(EinvoiceError::MissingPartyAddressField {
                role: "seller",
                field: "postal_code",
            })
        );

        let mut no_buyer_city = base.clone();
        no_buyer_city.buyer.city = "".to_owned();
        assert_eq!(
            validate_en16931(&no_buyer_city, EinvoiceProfile::XRechnung30),
            Err(EinvoiceError::MissingPartyAddressField {
                role: "buyer",
                field: "city",
            })
        );

        let mut no_buyer_zip = base.clone();
        no_buyer_zip.buyer.postal_code = " ".to_owned();
        assert_eq!(
            validate_en16931(&no_buyer_zip, EinvoiceProfile::XRechnung30),
            Err(EinvoiceError::MissingPartyAddressField {
                role: "buyer",
                field: "postal_code",
            })
        );

        let mut no_contact = base.clone();
        no_contact.seller.contact_name = None;
        assert_eq!(
            validate_en16931(&no_contact, EinvoiceProfile::XRechnung30),
            Err(EinvoiceError::MissingSellerContact)
        );

        let mut bad_phone = base.clone();
        bad_phone.seller.contact_phone = Some("+12".to_owned());
        assert_eq!(
            validate_en16931(&bad_phone, EinvoiceProfile::XRechnung30),
            Err(EinvoiceError::InvalidSellerContactPhone)
        );

        let mut bad_contact_email = base.clone();
        bad_contact_email.seller.contact_email = Some("a@b.de".to_owned());
        assert_eq!(
            validate_en16931(&bad_contact_email, EinvoiceProfile::XRechnung30),
            Err(EinvoiceError::InvalidSellerContactEmail)
        );
        bad_contact_email.seller.contact_email = Some("foo.@bar.de".to_owned());
        assert_eq!(
            validate_en16931(&bad_contact_email, EinvoiceProfile::XRechnung30),
            Err(EinvoiceError::InvalidSellerContactEmail)
        );

        let mut no_seller_email = base.clone();
        no_seller_email.seller.email = None;
        assert_eq!(
            validate_en16931(&no_seller_email, EinvoiceProfile::XRechnung30),
            Err(EinvoiceError::MissingElectronicAddress { role: "seller" })
        );

        let mut no_buyer_email = base.clone();
        no_buyer_email.buyer.email = None;
        assert_eq!(
            validate_en16931(&no_buyer_email, EinvoiceProfile::XRechnung30),
            Err(EinvoiceError::MissingElectronicAddress { role: "buyer" })
        );

        let mut neg_price = base.clone();
        neg_price.lines[0].unit_price_cents = -100;
        assert_eq!(
            validate_en16931(&neg_price, EinvoiceProfile::ZugferdEn16931),
            Err(EinvoiceError::NegativeUnitPrice(0))
        );

        let mut rc_no_buyer_vat = base.clone();
        rc_no_buyer_vat.lines[0].tax_rule = TaxRule::ReverseCharge13b;
        rc_no_buyer_vat.buyer.vat_id = None;
        assert_eq!(
            validate_en16931(&rc_no_buyer_vat, EinvoiceProfile::ZugferdEn16931),
            Err(EinvoiceError::MissingBuyerVatIdForReverseCharge)
        );

        let mut zero_qty = base.clone();
        zero_qty.lines[0].quantity_milli = 0;
        assert_eq!(
            validate_en16931(&zero_qty, EinvoiceProfile::ZugferdEn16931),
            Err(EinvoiceError::NonPositiveQuantity(0))
        );

        let mut bad_bic = base.clone();
        bad_bic.seller.bic = Some("BAD!".to_owned());
        assert_eq!(
            validate_en16931(&bad_bic, EinvoiceProfile::ZugferdEn16931),
            Err(EinvoiceError::InvalidSellerBic)
        );
        let mut spaced_bic = base.clone();
        spaced_bic.seller.bic = Some("cobadeff xxx".to_owned());
        let bic_xml = render_cii_xml(&spaced_bic, EinvoiceProfile::ZugferdEn16931)
            .expect("valid BIC with spaces normalizes");
        assert!(bic_xml.contains("<ram:BICID>COBADEFFXXX</ram:BICID>"));

        let mut zf_no_emails = base.clone();
        zf_no_emails.seller.email = None;
        zf_no_emails.seller.contact_email = None;
        zf_no_emails.buyer.email = None;
        zf_no_emails.buyer.contact_email = None;
        assert!(validate_en16931(&zf_no_emails, EinvoiceProfile::ZugferdEn16931).is_ok());

        let mut zf_bad_seller_email = zf_no_emails.clone();
        zf_bad_seller_email.seller.email = Some("invalid-email".to_owned());
        assert_eq!(
            validate_en16931(&zf_bad_seller_email, EinvoiceProfile::ZugferdEn16931),
            Err(EinvoiceError::InvalidEmail { role: "seller" })
        );

        let mut zf_bad_buyer_email = zf_no_emails.clone();
        zf_bad_buyer_email.buyer.email = Some("a@b.de".to_owned());
        assert_eq!(
            validate_en16931(&zf_bad_buyer_email, EinvoiceProfile::ZugferdEn16931),
            Err(EinvoiceError::InvalidEmail { role: "buyer" })
        );

        let mut zf_bad_contact_email = zf_no_emails;
        zf_bad_contact_email.seller.contact_email = Some("foo.@bar.de".to_owned());
        assert_eq!(
            validate_en16931(&zf_bad_contact_email, EinvoiceProfile::ZugferdEn16931),
            Err(EinvoiceError::InvalidSellerContactEmail)
        );

        let mut empty_lines = base;
        empty_lines.lines.clear();
        assert_eq!(
            validate_en16931(&empty_lines, EinvoiceProfile::ZugferdEn16931),
            Err(EinvoiceError::InvalidLineCount(0))
        );
    }
}
