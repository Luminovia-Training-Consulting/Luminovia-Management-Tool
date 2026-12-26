//! German statutory tax calculation and DATEV SKR03/SKR04 account mapping.
//!
//! All monetary calculations use exact `i128`/`u128` half-away-from-zero integer
//! arithmetic in euro cents without floating-point rounding.

use serde::{Deserialize, Serialize};

/// Supported German standard charts of accounts (DATEV Kontenrahmen).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChartOfAccounts {
    /// Standardkontenrahmen 03 (Prozessgliederungsprinzip).
    Skr03,
    /// Standardkontenrahmen 04 (Abschlussgliederungsprinzip).
    Skr04,
}

/// Statutory German VAT treatment rules supported by Luminovia invoicing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TaxRule {
    /// Standard German VAT rate (19 %, EN 16931 category `S`).
    Standard19,
    /// Reduced German VAT rate (7 %, EN 16931 category `S`).
    Reduced7,
    /// VAT-exempt educational services under § 4 Nr. 21 UStG (EN 16931 category `E`).
    EducationExempt4_21,
    /// Reverse charge under § 13b UStG (EN 16931 category `AE`).
    ReverseCharge13b,
    /// Small business exemption under § 19 UStG (EN 16931 category `E`).
    SmallBusiness19,
    /// Zero-rated export supply under § 4 Nr. 1a UStG (EN 16931 category `G`).
    ZeroRatedExport,
}

/// High-level accounting booking category mapped onto SKR03/SKR04 accounts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BookingCategory {
    CustomerInvoice,
    CustomerCreditNote,
    CustomerPayment,
    LecturerInvoice,
    ExpenseTravel,
    ExpenseMeals,
    ExpenseLodging,
    ExpenseGeneral,
    Bank,
}

/// Exact integer-cent tax breakdown and EN 16931 / statutory notice metadata.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
pub struct TaxBreakdown {
    pub net_cents: i64,
    pub vat_cents: i64,
    pub gross_cents: i64,
    pub rate_bps: u32,
    pub en16931_category: &'static str,
    pub exemption_reason_code: Option<&'static str>,
    pub legal_notice_de: Option<&'static str>,
    pub legal_notice_en: Option<&'static str>,
}

/// DATEV account, contra-account, BU tax key, and German ledger label.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
pub struct AccountMapping {
    pub account: &'static str,
    pub contra_account: &'static str,
    pub bu_key: &'static str,
    pub label: &'static str,
}

const DEBTOR_ACCOUNT: &str = "10000";
const CREDITOR_ACCOUNT: &str = "70000";
const BANK_SKR03: &str = "1200";
const BANK_SKR04: &str = "1800";

const NOTICE_EDU_DE: &str = "Steuerfreie Bildungsleistung gemäß § 4 Nr. 21 UStG.";
const NOTICE_EDU_EN: &str =
    "VAT-exempt educational service pursuant to Section 4 No. 21 German VAT Act (UStG).";
const NOTICE_RC_DE: &str =
    "Steuerschuldnerschaft des Leistungsempfängers (Reverse Charge gemäß § 13b UStG).";
const NOTICE_RC_EN: &str = "Reverse charge: VAT liability transferred to the recipient pursuant to Section 13b German VAT Act (UStG).";
const NOTICE_RC_AU_EU_DE: &str = "Steuerschuldnerschaft des Leistungsempfängers gemäß § 13b Abs. 2 Nr. 1 i. V. m. § 13b Abs. 5 UStG (Drittland-Leistungserbringer). GST-freier Dienstleistungsexport aus Australien gem. Section 38-190(1) GST Act 1999.";
const NOTICE_RC_AU_EU_EN: &str = "Reverse charge: VAT liability transfers to the recipient pursuant to Section 13b(2) No. 1 and (5) German VAT Act (UStG, third-country supplier). GST-free export of services from Australia under Section 38-190(1) A New Tax System (Goods and Services Tax) Act 1999 (Cth).";
const NOTICE_RC_THIRD_EU_DE: &str = "Steuerschuldnerschaft des Leistungsempfängers gemäß § 13b Abs. 2 Nr. 1 i. V. m. § 13b Abs. 5 UStG (im Drittland ansässiger Unternehmer).";
const NOTICE_RC_THIRD_EU_EN: &str = "Reverse charge: VAT liability transfers to the recipient pursuant to Section 13b(2) No. 1 and (5) German VAT Act (UStG, third-country supplier).";
const NOTICE_RC_INTRA_EU_DE: &str = "Steuerschuldnerschaft des Leistungsempfängers gemäß § 13b Abs. 1 i. V. m. § 13b Abs. 5 UStG (innergemeinschaftliche sonstige Leistung / Reverse Charge).";
const NOTICE_RC_INTRA_EU_EN: &str = "Reverse charge: VAT liability transfers to the recipient pursuant to Section 13b(1) and (5) German VAT Act (UStG) / Art. 196 EU VAT Directive.";
const NOTICE_SMALL_DE: &str = "Kein Ausweis von Umsatzsteuer, da Kleinunternehmer gemäß § 19 UStG.";
const NOTICE_SMALL_EN: &str =
    "No VAT charged pursuant to Section 19 German VAT Act (small business regulation).";
const NOTICE_EXPORT_DE: &str =
    "Steuerfreie Ausfuhrlieferung / Leistung in ein Drittland gemäß § 4 Nr. 1a UStG.";
const NOTICE_EXPORT_EN: &str =
    "Zero-rated export supply outside the EU pursuant to Section 4 No. 1a German VAT Act (UStG).";

const ATO_ABN_WEIGHTS: [i32; 11] = [10, 1, 3, 5, 7, 9, 11, 13, 15, 17, 19];

/// Rounds `amount_cents * rate_bps / 10_000` half away from zero without floats.
fn round_bps_half_away_from_zero(amount_cents: i64, rate_bps: u32) -> i64 {
    if rate_bps == 0 || amount_cents == 0 {
        return 0;
    }
    let abs_amount = i128::from(amount_cents).unsigned_abs();
    let numerator = abs_amount.saturating_mul(u128::from(rate_bps));
    let rounded = numerator.saturating_add(5_000) / 10_000;
    let abs_i64 = i64::try_from(rounded).unwrap_or(i64::MAX);
    if amount_cents < 0 {
        abs_i64.saturating_neg()
    } else {
        abs_i64
    }
}

/// Computes exact VAT and gross amounts for a net euro-cent amount and tax rule.
///
/// Negative `net_cents` values (such as credit-note adjustments) use
/// sign-preserving half-away-from-zero rounding.
pub fn compute_tax_breakdown(net_cents: i64, rule: TaxRule) -> TaxBreakdown {
    let (rate_bps, en16931_category, exemption_reason_code, legal_notice_de, legal_notice_en) =
        match rule {
            TaxRule::Standard19 => (1_900, "S", None, None, None),
            TaxRule::Reduced7 => (700, "S", None, None, None),
            TaxRule::EducationExempt4_21 => (
                0,
                "E",
                Some("VATEX-EU-132-1I"),
                Some(NOTICE_EDU_DE),
                Some(NOTICE_EDU_EN),
            ),
            TaxRule::ReverseCharge13b => (
                0,
                "AE",
                Some("VATEX-EU-AE"),
                Some(NOTICE_RC_DE),
                Some(NOTICE_RC_EN),
            ),
            TaxRule::SmallBusiness19 => {
                (0, "E", None, Some(NOTICE_SMALL_DE), Some(NOTICE_SMALL_EN))
            }
            TaxRule::ZeroRatedExport => (
                0,
                "G",
                Some("VATEX-EU-G"),
                Some(NOTICE_EXPORT_DE),
                Some(NOTICE_EXPORT_EN),
            ),
        };

    let vat_cents = round_bps_half_away_from_zero(net_cents, rate_bps);
    let gross_cents = net_cents.saturating_add(vat_cents);

    TaxBreakdown {
        net_cents,
        vat_cents,
        gross_cents,
        rate_bps,
        en16931_category,
        exemption_reason_code,
        legal_notice_de,
        legal_notice_en,
    }
}

fn input_tax_bu_key(rule: TaxRule) -> &'static str {
    match rule {
        TaxRule::Standard19 => "9",
        TaxRule::Reduced7 => "8",
        TaxRule::ReverseCharge13b => "40",
        TaxRule::EducationExempt4_21 | TaxRule::SmallBusiness19 | TaxRule::ZeroRatedExport => "",
    }
}

fn input_tax_suffix(rule: TaxRule) -> &'static str {
    match rule {
        TaxRule::Standard19 => "19 % VSt",
        TaxRule::Reduced7 => "7 % VSt",
        TaxRule::EducationExempt4_21 => "steuerfrei § 4 Nr. 21 UStG",
        TaxRule::ReverseCharge13b => "§ 13b UStG",
        TaxRule::SmallBusiness19 => "Kleinunternehmer § 19 UStG",
        TaxRule::ZeroRatedExport => "steuerfrei (Drittland)",
    }
}

fn skr03_mapping(category: BookingCategory, rule: TaxRule) -> AccountMapping {
    match category {
        BookingCategory::CustomerInvoice => match rule {
            TaxRule::Standard19 => AccountMapping {
                account: "8400",
                contra_account: DEBTOR_ACCOUNT,
                bu_key: "3",
                label: "Erlöse 19 % USt",
            },
            TaxRule::Reduced7 => AccountMapping {
                account: "8300",
                contra_account: DEBTOR_ACCOUNT,
                bu_key: "2",
                label: "Erlöse 7 % USt",
            },
            TaxRule::EducationExempt4_21 => AccountMapping {
                account: "8100",
                contra_account: DEBTOR_ACCOUNT,
                bu_key: "",
                label: "Steuerfreie Umsätze § 4 Nr. 21 UStG",
            },
            TaxRule::ReverseCharge13b => AccountMapping {
                account: "8337",
                contra_account: DEBTOR_ACCOUNT,
                bu_key: "40",
                label: "Erlöse aus Leistungen § 13b UStG",
            },
            TaxRule::SmallBusiness19 => AccountMapping {
                account: "8195",
                contra_account: DEBTOR_ACCOUNT,
                bu_key: "",
                label: "Erlöse als Kleinunternehmer § 19 UStG",
            },
            TaxRule::ZeroRatedExport => AccountMapping {
                account: "8120",
                contra_account: DEBTOR_ACCOUNT,
                bu_key: "",
                label: "Steuerfreie Umsätze § 4 Nr. 1a UStG (Export)",
            },
        },
        BookingCategory::CustomerCreditNote => match rule {
            TaxRule::Standard19 => AccountMapping {
                account: "8736",
                contra_account: DEBTOR_ACCOUNT,
                bu_key: "3",
                label: "Erlösschmälerungen / Gutschriften 19 % USt",
            },
            TaxRule::Reduced7 => AccountMapping {
                account: "8731",
                contra_account: DEBTOR_ACCOUNT,
                bu_key: "2",
                label: "Erlösschmälerungen / Gutschriften 7 % USt",
            },
            TaxRule::EducationExempt4_21 => AccountMapping {
                account: "8100",
                contra_account: DEBTOR_ACCOUNT,
                bu_key: "",
                label: "Gutschrift steuerfreie Umsätze § 4 Nr. 21 UStG",
            },
            TaxRule::ReverseCharge13b => AccountMapping {
                account: "8337",
                contra_account: DEBTOR_ACCOUNT,
                bu_key: "40",
                label: "Gutschrift Leistungen § 13b UStG",
            },
            TaxRule::SmallBusiness19 => AccountMapping {
                account: "8195",
                contra_account: DEBTOR_ACCOUNT,
                bu_key: "",
                label: "Gutschrift Kleinunternehmer § 19 UStG",
            },
            TaxRule::ZeroRatedExport => AccountMapping {
                account: "8120",
                contra_account: DEBTOR_ACCOUNT,
                bu_key: "",
                label: "Gutschrift steuerfreie Ausfuhr § 4 Nr. 1a UStG",
            },
        },
        BookingCategory::CustomerPayment => AccountMapping {
            account: BANK_SKR03,
            contra_account: DEBTOR_ACCOUNT,
            bu_key: "",
            label: "Zahlungseingang Bank",
        },
        BookingCategory::LecturerInvoice => {
            let (account, label) = match rule {
                TaxRule::Standard19 => ("3100", "Fremdleistungen Dozenten 19 % VSt"),
                TaxRule::Reduced7 => ("3100", "Fremdleistungen Dozenten 7 % VSt"),
                TaxRule::EducationExempt4_21 => (
                    "3100",
                    "Fremdleistungen Dozenten steuerfrei § 4 Nr. 21 UStG",
                ),
                TaxRule::ReverseCharge13b => ("3123", "Fremdleistungen Dozenten § 13b UStG"),
                TaxRule::SmallBusiness19 => (
                    "3100",
                    "Fremdleistungen Dozenten Kleinunternehmer § 19 UStG",
                ),
                TaxRule::ZeroRatedExport => {
                    ("3100", "Fremdleistungen Dozenten steuerfrei (Drittland)")
                }
            };
            AccountMapping {
                account,
                contra_account: CREDITOR_ACCOUNT,
                bu_key: input_tax_bu_key(rule),
                label,
            }
        }
        BookingCategory::ExpenseTravel => AccountMapping {
            account: "4660",
            contra_account: CREDITOR_ACCOUNT,
            bu_key: input_tax_bu_key(rule),
            label: match rule {
                TaxRule::Standard19 => "Reisekosten Fahrtkosten 19 % VSt",
                TaxRule::Reduced7 => "Reisekosten Fahrtkosten 7 % VSt",
                TaxRule::EducationExempt4_21 => "Reisekosten Fahrtkosten steuerfrei",
                TaxRule::ReverseCharge13b => "Reisekosten Fahrtkosten § 13b UStG",
                TaxRule::SmallBusiness19 => "Reisekosten Fahrtkosten ohne VSt (§ 19 UStG)",
                TaxRule::ZeroRatedExport => "Reisekosten Fahrtkosten Drittland",
            },
        },
        BookingCategory::ExpenseMeals => AccountMapping {
            account: "4664",
            contra_account: CREDITOR_ACCOUNT,
            bu_key: input_tax_bu_key(rule),
            label: match rule {
                TaxRule::Standard19 => "Reisekosten Verpflegungsmehraufwand 19 % VSt",
                TaxRule::Reduced7 => "Reisekosten Verpflegungsmehraufwand 7 % VSt",
                TaxRule::EducationExempt4_21 => "Reisekosten Verpflegungsmehraufwand steuerfrei",
                TaxRule::ReverseCharge13b => "Reisekosten Verpflegungsmehraufwand § 13b UStG",
                TaxRule::SmallBusiness19 => {
                    "Reisekosten Verpflegungsmehraufwand ohne VSt (§ 19 UStG)"
                }
                TaxRule::ZeroRatedExport => "Reisekosten Verpflegungsmehraufwand Drittland",
            },
        },
        BookingCategory::ExpenseLodging => AccountMapping {
            account: "4666",
            contra_account: CREDITOR_ACCOUNT,
            bu_key: input_tax_bu_key(rule),
            label: match rule {
                TaxRule::Standard19 => "Reisekosten Übernachtung 19 % VSt",
                TaxRule::Reduced7 => "Reisekosten Übernachtung 7 % VSt",
                TaxRule::EducationExempt4_21 => "Reisekosten Übernachtung steuerfrei",
                TaxRule::ReverseCharge13b => "Reisekosten Übernachtung § 13b UStG",
                TaxRule::SmallBusiness19 => "Reisekosten Übernachtung ohne VSt (§ 19 UStG)",
                TaxRule::ZeroRatedExport => "Reisekosten Übernachtung Drittland",
            },
        },
        BookingCategory::ExpenseGeneral => AccountMapping {
            account: "4980",
            contra_account: CREDITOR_ACCOUNT,
            bu_key: input_tax_bu_key(rule),
            label: match rule {
                TaxRule::Standard19 => "Betriebsbedarf / Sonstiger Aufwand 19 % VSt",
                TaxRule::Reduced7 => "Betriebsbedarf / Sonstiger Aufwand 7 % VSt",
                TaxRule::EducationExempt4_21 => "Betriebsbedarf / Sonstiger Aufwand steuerfrei",
                TaxRule::ReverseCharge13b => "Betriebsbedarf / Sonstiger Aufwand § 13b UStG",
                TaxRule::SmallBusiness19 => {
                    "Betriebsbedarf / Sonstiger Aufwand ohne VSt (§ 19 UStG)"
                }
                TaxRule::ZeroRatedExport => "Betriebsbedarf / Sonstiger Aufwand Drittland",
            },
        },
        BookingCategory::Bank => AccountMapping {
            account: BANK_SKR03,
            contra_account: DEBTOR_ACCOUNT,
            bu_key: "",
            label: "Bank",
        },
    }
}

fn skr04_mapping(category: BookingCategory, rule: TaxRule) -> AccountMapping {
    match category {
        BookingCategory::CustomerInvoice => match rule {
            TaxRule::Standard19 => AccountMapping {
                account: "4400",
                contra_account: DEBTOR_ACCOUNT,
                bu_key: "3",
                label: "Erlöse 19 % USt",
            },
            TaxRule::Reduced7 => AccountMapping {
                account: "4300",
                contra_account: DEBTOR_ACCOUNT,
                bu_key: "2",
                label: "Erlöse 7 % USt",
            },
            TaxRule::EducationExempt4_21 => AccountMapping {
                account: "4100",
                contra_account: DEBTOR_ACCOUNT,
                bu_key: "",
                label: "Steuerfreie Umsätze § 4 Nr. 21 UStG",
            },
            TaxRule::ReverseCharge13b => AccountMapping {
                account: "4337",
                contra_account: DEBTOR_ACCOUNT,
                bu_key: "40",
                label: "Erlöse aus Leistungen § 13b UStG",
            },
            TaxRule::SmallBusiness19 => AccountMapping {
                account: "4185",
                contra_account: DEBTOR_ACCOUNT,
                bu_key: "",
                label: "Erlöse als Kleinunternehmer § 19 UStG",
            },
            TaxRule::ZeroRatedExport => AccountMapping {
                account: "4120",
                contra_account: DEBTOR_ACCOUNT,
                bu_key: "",
                label: "Steuerfreie Umsätze § 4 Nr. 1a UStG (Export)",
            },
        },
        BookingCategory::CustomerCreditNote => match rule {
            TaxRule::Standard19 => AccountMapping {
                account: "4736",
                contra_account: DEBTOR_ACCOUNT,
                bu_key: "3",
                label: "Erlösschmälerungen / Gutschriften 19 % USt",
            },
            TaxRule::Reduced7 => AccountMapping {
                account: "4731",
                contra_account: DEBTOR_ACCOUNT,
                bu_key: "2",
                label: "Erlösschmälerungen / Gutschriften 7 % USt",
            },
            TaxRule::EducationExempt4_21 => AccountMapping {
                account: "4100",
                contra_account: DEBTOR_ACCOUNT,
                bu_key: "",
                label: "Gutschrift steuerfreie Umsätze § 4 Nr. 21 UStG",
            },
            TaxRule::ReverseCharge13b => AccountMapping {
                account: "4337",
                contra_account: DEBTOR_ACCOUNT,
                bu_key: "40",
                label: "Gutschrift Leistungen § 13b UStG",
            },
            TaxRule::SmallBusiness19 => AccountMapping {
                account: "4185",
                contra_account: DEBTOR_ACCOUNT,
                bu_key: "",
                label: "Gutschrift Kleinunternehmer § 19 UStG",
            },
            TaxRule::ZeroRatedExport => AccountMapping {
                account: "4120",
                contra_account: DEBTOR_ACCOUNT,
                bu_key: "",
                label: "Gutschrift steuerfreie Ausfuhr § 4 Nr. 1a UStG",
            },
        },
        BookingCategory::CustomerPayment => AccountMapping {
            account: BANK_SKR04,
            contra_account: DEBTOR_ACCOUNT,
            bu_key: "",
            label: "Zahlungseingang Bank",
        },
        BookingCategory::LecturerInvoice => {
            let (account, label) = match rule {
                TaxRule::Standard19 => ("5900", "Fremdleistungen Dozenten 19 % VSt"),
                TaxRule::Reduced7 => ("5900", "Fremdleistungen Dozenten 7 % VSt"),
                TaxRule::EducationExempt4_21 => (
                    "5900",
                    "Fremdleistungen Dozenten steuerfrei § 4 Nr. 21 UStG",
                ),
                TaxRule::ReverseCharge13b => ("5923", "Fremdleistungen Dozenten § 13b UStG"),
                TaxRule::SmallBusiness19 => (
                    "5900",
                    "Fremdleistungen Dozenten Kleinunternehmer § 19 UStG",
                ),
                TaxRule::ZeroRatedExport => {
                    ("5900", "Fremdleistungen Dozenten steuerfrei (Drittland)")
                }
            };
            AccountMapping {
                account,
                contra_account: CREDITOR_ACCOUNT,
                bu_key: input_tax_bu_key(rule),
                label,
            }
        }
        BookingCategory::ExpenseTravel => AccountMapping {
            account: "6650",
            contra_account: CREDITOR_ACCOUNT,
            bu_key: input_tax_bu_key(rule),
            label: match rule {
                TaxRule::Standard19 => "Reisekosten Fahrtkosten 19 % VSt",
                TaxRule::Reduced7 => "Reisekosten Fahrtkosten 7 % VSt",
                TaxRule::EducationExempt4_21 => "Reisekosten Fahrtkosten steuerfrei",
                TaxRule::ReverseCharge13b => "Reisekosten Fahrtkosten § 13b UStG",
                TaxRule::SmallBusiness19 => "Reisekosten Fahrtkosten ohne VSt (§ 19 UStG)",
                TaxRule::ZeroRatedExport => "Reisekosten Fahrtkosten Drittland",
            },
        },
        BookingCategory::ExpenseMeals => AccountMapping {
            account: "6660",
            contra_account: CREDITOR_ACCOUNT,
            bu_key: input_tax_bu_key(rule),
            label: match rule {
                TaxRule::Standard19 => "Reisekosten Verpflegungsmehraufwand 19 % VSt",
                TaxRule::Reduced7 => "Reisekosten Verpflegungsmehraufwand 7 % VSt",
                TaxRule::EducationExempt4_21 => "Reisekosten Verpflegungsmehraufwand steuerfrei",
                TaxRule::ReverseCharge13b => "Reisekosten Verpflegungsmehraufwand § 13b UStG",
                TaxRule::SmallBusiness19 => {
                    "Reisekosten Verpflegungsmehraufwand ohne VSt (§ 19 UStG)"
                }
                TaxRule::ZeroRatedExport => "Reisekosten Verpflegungsmehraufwand Drittland",
            },
        },
        BookingCategory::ExpenseLodging => AccountMapping {
            account: "6664",
            contra_account: CREDITOR_ACCOUNT,
            bu_key: input_tax_bu_key(rule),
            label: match rule {
                TaxRule::Standard19 => "Reisekosten Übernachtung 19 % VSt",
                TaxRule::Reduced7 => "Reisekosten Übernachtung 7 % VSt",
                TaxRule::EducationExempt4_21 => "Reisekosten Übernachtung steuerfrei",
                TaxRule::ReverseCharge13b => "Reisekosten Übernachtung § 13b UStG",
                TaxRule::SmallBusiness19 => "Reisekosten Übernachtung ohne VSt (§ 19 UStG)",
                TaxRule::ZeroRatedExport => "Reisekosten Übernachtung Drittland",
            },
        },
        BookingCategory::ExpenseGeneral => AccountMapping {
            account: "6800",
            contra_account: CREDITOR_ACCOUNT,
            bu_key: input_tax_bu_key(rule),
            label: match input_tax_suffix(rule) {
                "19 % VSt" => "Sonstiger Aufwand / Betriebsbedarf 19 % VSt",
                "7 % VSt" => "Sonstiger Aufwand / Betriebsbedarf 7 % VSt",
                "steuerfrei § 4 Nr. 21 UStG" => "Sonstiger Aufwand / Betriebsbedarf steuerfrei",
                "§ 13b UStG" => "Sonstiger Aufwand / Betriebsbedarf § 13b UStG",
                "Kleinunternehmer § 19 UStG" => {
                    "Sonstiger Aufwand / Betriebsbedarf ohne VSt (§ 19 UStG)"
                }
                _ => "Sonstiger Aufwand / Betriebsbedarf Drittland",
            },
        },
        BookingCategory::Bank => AccountMapping {
            account: BANK_SKR04,
            contra_account: DEBTOR_ACCOUNT,
            bu_key: "",
            label: "Bank",
        },
    }
}

/// Returns the DATEV SKR03 or SKR04 account mapping for a booking category and tax rule.
pub fn account_mapping(
    chart: ChartOfAccounts,
    category: BookingCategory,
    rule: TaxRule,
) -> AccountMapping {
    match chart {
        ChartOfAccounts::Skr03 => skr03_mapping(category, rule),
        ChartOfAccounts::Skr04 => skr04_mapping(category, rule),
    }
}

/// Validates a trimmed uppercase EU VAT identifier (`^[A-Z]{2}[A-Z0-9]{2,12}$`).
pub fn is_valid_eu_vat_id(raw: &str) -> bool {
    let bytes = raw.trim().as_bytes();
    if !(4..=14).contains(&bytes.len()) {
        return false;
    }
    bytes[0].is_ascii_uppercase()
        && bytes[1].is_ascii_uppercase()
        && bytes[2..]
            .iter()
            .all(|byte| byte.is_ascii_uppercase() || byte.is_ascii_digit())
}

/// Returns `true` when `country_code` is one of the 27 EU member states (ISO 3166-1 alpha-2).
pub fn is_eu_member_state(country_code: &str) -> bool {
    let bytes = country_code.trim().as_bytes();
    if bytes.len() != 2 {
        return false;
    }
    let upper = [bytes[0].to_ascii_uppercase(), bytes[1].to_ascii_uppercase()];
    matches!(
        &upper,
        b"AT"
            | b"BE"
            | b"BG"
            | b"HR"
            | b"CY"
            | b"CZ"
            | b"DK"
            | b"EE"
            | b"FI"
            | b"FR"
            | b"DE"
            | b"GR"
            | b"HU"
            | b"IE"
            | b"IT"
            | b"LV"
            | b"LT"
            | b"LU"
            | b"MT"
            | b"NL"
            | b"PL"
            | b"PT"
            | b"RO"
            | b"SK"
            | b"SI"
            | b"ES"
            | b"SE"
    )
}

/// Normalizes an Australian Business Number (ABN) to 11 digits and verifies the ATO mod-89 checksum.
pub fn normalize_au_abn(raw: &str) -> Option<String> {
    let mut s = raw.trim();
    if s.len() >= 3 && s.as_bytes()[..3].eq_ignore_ascii_case(b"ABN") {
        s = s[3..]
            .trim_start_matches(|ch: char| ch == ':' || ch == '-' || ch.is_ascii_whitespace());
    }
    let mut digits = String::with_capacity(11);
    for ch in s.chars() {
        if ch == ' ' || ch == '-' {
            continue;
        }
        if !ch.is_ascii_digit() {
            return None;
        }
        digits.push(ch);
    }
    if digits.len() != 11 {
        return None;
    }
    let sum: i32 = digits
        .bytes()
        .enumerate()
        .zip(ATO_ABN_WEIGHTS)
        .map(|((idx, byte), weight)| {
            let digit = i32::from(byte - b'0') - i32::from(idx == 0);
            digit * weight
        })
        .sum();
    (sum % 89 == 0).then_some(digits)
}

/// Returns `true` when `raw` is a valid Australian Business Number (ABN).
pub fn is_valid_au_abn(raw: &str) -> bool {
    normalize_au_abn(raw).is_some()
}

/// Formats a valid Australian Business Number as `"XX XXX XXX XXX"`.
pub fn format_au_abn(raw: &str) -> Option<String> {
    let d = normalize_au_abn(raw)?;
    Some(format!(
        "{} {} {} {}",
        &d[0..2],
        &d[2..5],
        &d[5..8],
        &d[8..11]
    ))
}

/// Returns the German and English statutory reverse-charge notices for a seller/buyer country pair.
pub fn reverse_charge_legal_notice(
    seller_country: &str,
    buyer_country: &str,
) -> (&'static str, &'static str) {
    let seller = seller_country.trim().to_ascii_uppercase();
    let buyer = buyer_country.trim().to_ascii_uppercase();
    if seller == "AU" && is_eu_member_state(&buyer) {
        (NOTICE_RC_AU_EU_DE, NOTICE_RC_AU_EU_EN)
    } else if !is_eu_member_state(&seller) && is_eu_member_state(&buyer) {
        (NOTICE_RC_THIRD_EU_DE, NOTICE_RC_THIRD_EU_EN)
    } else if is_eu_member_state(&seller) && is_eu_member_state(&buyer) && seller != buyer {
        (NOTICE_RC_INTRA_EU_DE, NOTICE_RC_INTRA_EU_EN)
    } else {
        (NOTICE_RC_DE, NOTICE_RC_EN)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn computes_standard_and_reduced_vat_with_half_away_from_zero() {
        let std_100 = compute_tax_breakdown(10_000, TaxRule::Standard19);
        assert_eq!(std_100.net_cents, 10_000);
        assert_eq!(std_100.vat_cents, 1_900);
        assert_eq!(std_100.gross_cents, 11_900);
        assert_eq!(std_100.rate_bps, 1_900);
        assert_eq!(std_100.en16931_category, "S");
        assert_eq!(std_100.exemption_reason_code, None);
        assert_eq!(std_100.legal_notice_de, None);
        assert_eq!(std_100.legal_notice_en, None);

        // 50 * 0.19 = 9.5 -> rounds half away from zero to 10.
        let half_pos = compute_tax_breakdown(50, TaxRule::Standard19);
        assert_eq!(half_pos.vat_cents, 10);
        assert_eq!(half_pos.gross_cents, 60);

        // -50 * 0.19 = -9.5 -> sign-preserving half away from zero to -10.
        let half_neg = compute_tax_breakdown(-50, TaxRule::Standard19);
        assert_eq!(half_neg.vat_cents, -10);
        assert_eq!(half_neg.gross_cents, -60);

        // 23 * 0.19 = 4.37 -> 4; 24 * 0.19 = 4.56 -> 5.
        assert_eq!(compute_tax_breakdown(23, TaxRule::Standard19).vat_cents, 4);
        assert_eq!(compute_tax_breakdown(24, TaxRule::Standard19).vat_cents, 5);

        let reduced = compute_tax_breakdown(1_000, TaxRule::Reduced7);
        assert_eq!(reduced.vat_cents, 70);
        assert_eq!(reduced.gross_cents, 1_070);
        assert_eq!(reduced.rate_bps, 700);
        assert_eq!(reduced.en16931_category, "S");
    }

    #[test]
    fn computes_exempt_reverse_charge_small_business_and_export_breakdowns() {
        let edu = compute_tax_breakdown(50_000, TaxRule::EducationExempt4_21);
        assert_eq!(edu.vat_cents, 0);
        assert_eq!(edu.gross_cents, 50_000);
        assert_eq!(edu.en16931_category, "E");
        assert_eq!(edu.exemption_reason_code, Some("VATEX-EU-132-1I"));
        assert!(
            edu.legal_notice_de
                .is_some_and(|s| s.contains("§ 4 Nr. 21"))
        );
        assert!(
            edu.legal_notice_en
                .is_some_and(|s| s.contains("Section 4 No. 21"))
        );

        let rc = compute_tax_breakdown(50_000, TaxRule::ReverseCharge13b);
        assert_eq!(rc.vat_cents, 0);
        assert_eq!(rc.gross_cents, 50_000);
        assert_eq!(rc.en16931_category, "AE");
        assert_eq!(rc.exemption_reason_code, Some("VATEX-EU-AE"));
        assert!(rc.legal_notice_de.is_some_and(|s| s.contains("§ 13b")));
        assert!(
            rc.legal_notice_en
                .is_some_and(|s| s.contains("Reverse charge"))
        );

        let small = compute_tax_breakdown(12_345, TaxRule::SmallBusiness19);
        assert_eq!(small.vat_cents, 0);
        assert_eq!(small.en16931_category, "E");
        assert_eq!(small.exemption_reason_code, None);
        assert_eq!(
            small.legal_notice_de,
            Some("Kein Ausweis von Umsatzsteuer, da Kleinunternehmer gemäß § 19 UStG.")
        );
        assert!(
            small
                .legal_notice_en
                .is_some_and(|s| s.contains("Section 19"))
        );

        let export = compute_tax_breakdown(12_345, TaxRule::ZeroRatedExport);
        assert_eq!(export.vat_cents, 0);
        assert_eq!(export.en16931_category, "G");
        assert_eq!(export.exemption_reason_code, Some("VATEX-EU-G"));
        assert!(
            export
                .legal_notice_de
                .is_some_and(|s| s.contains("§ 4 Nr. 1a"))
        );
    }

    #[test]
    fn validates_eu_member_states_au_abn_and_reverse_charge_notices() {
        for code in [
            "AT", "BE", "BG", "HR", "CY", "CZ", "DK", "EE", "FI", "FR", "DE", "GR", "HU", "IE",
            "IT", "LV", "LT", "LU", "MT", "NL", "PL", "PT", "RO", "SK", "SI", "ES", "SE",
        ] {
            assert!(is_eu_member_state(code), "{code}");
        }
        assert!(is_eu_member_state(" de "));
        assert!(!is_eu_member_state("AU"));
        assert!(!is_eu_member_state("CH"));
        assert!(!is_eu_member_state("GB"));
        assert!(!is_eu_member_state("US"));
        assert!(!is_eu_member_state("DEU"));

        assert_eq!(
            normalize_au_abn("51 824 753 556"),
            Some("51824753556".to_owned())
        );
        assert_eq!(
            normalize_au_abn("ABN 51-824-753-556"),
            Some("51824753556".to_owned())
        );
        assert_eq!(
            normalize_au_abn("  abn: 51824753556  "),
            Some("51824753556".to_owned())
        );
        assert_eq!(
            format_au_abn("ABN 51-824-753-556"),
            Some("51 824 753 556".to_owned())
        );
        assert!(is_valid_au_abn("51 824 753 556"));
        assert!(!is_valid_au_abn("51 824 753 557"));
        assert!(!is_valid_au_abn("51 824 753 55"));
        assert!(!is_valid_au_abn("51 824 753 5560"));
        assert!(!is_valid_au_abn("ABN 5182475355A"));
        assert_eq!(format_au_abn("51 824 753 557"), None);

        let (au_de, au_en) = reverse_charge_legal_notice(" au ", "de");
        assert!(au_de.contains("§ 13b Abs. 2 Nr. 1"));
        assert!(au_de.contains("Section 38-190(1) GST Act 1999"));
        assert!(au_en.contains("Section 13b(2) No. 1"));
        assert!(au_en.contains("Section 38-190(1)"));

        let (us_de, us_en) = reverse_charge_legal_notice("US", "FR");
        assert!(us_de.contains("§ 13b Abs. 2 Nr. 1"));
        assert!(!us_de.contains("Australien"));
        assert!(us_en.contains("third-country supplier"));

        let (eu_de, eu_en) = reverse_charge_legal_notice("AT", "DE");
        assert!(eu_de.contains("§ 13b Abs. 1"));
        assert!(eu_en.contains("Art. 196 EU VAT Directive"));

        assert_eq!(
            reverse_charge_legal_notice("DE", "DE"),
            (NOTICE_RC_DE, NOTICE_RC_EN)
        );
        assert_eq!(
            reverse_charge_legal_notice("DE", "AU"),
            (NOTICE_RC_DE, NOTICE_RC_EN)
        );
    }

    #[test]
    fn handles_zero_and_extreme_net_amounts_without_overflow() {
        assert_eq!(compute_tax_breakdown(0, TaxRule::Standard19).vat_cents, 0);
        let max_bd = compute_tax_breakdown(i64::MAX, TaxRule::Standard19);
        assert_eq!(max_bd.gross_cents, i64::MAX);
        let min_bd = compute_tax_breakdown(i64::MIN, TaxRule::Standard19);
        assert_eq!(min_bd.gross_cents, i64::MIN);
    }

    #[test]
    fn maps_skr03_and_skr04_accounts_accurately() {
        let inv_19_03 = account_mapping(
            ChartOfAccounts::Skr03,
            BookingCategory::CustomerInvoice,
            TaxRule::Standard19,
        );
        assert_eq!(inv_19_03.account, "8400");
        assert_eq!(inv_19_03.contra_account, "10000");
        assert_eq!(inv_19_03.bu_key, "3");

        let inv_7_03 = account_mapping(
            ChartOfAccounts::Skr03,
            BookingCategory::CustomerInvoice,
            TaxRule::Reduced7,
        );
        assert_eq!(inv_7_03.account, "8300");
        assert_eq!(inv_7_03.bu_key, "2");

        let edu_03 = account_mapping(
            ChartOfAccounts::Skr03,
            BookingCategory::CustomerInvoice,
            TaxRule::EducationExempt4_21,
        );
        assert_eq!(edu_03.account, "8100");
        assert_eq!(edu_03.bu_key, "");

        let rc_03 = account_mapping(
            ChartOfAccounts::Skr03,
            BookingCategory::CustomerInvoice,
            TaxRule::ReverseCharge13b,
        );
        assert_eq!(rc_03.account, "8337");
        assert_eq!(rc_03.bu_key, "40");

        let cn_03 = account_mapping(
            ChartOfAccounts::Skr03,
            BookingCategory::CustomerCreditNote,
            TaxRule::Standard19,
        );
        assert_eq!(cn_03.account, "8736");
        assert_eq!(cn_03.bu_key, "3");

        let lec_03 = account_mapping(
            ChartOfAccounts::Skr03,
            BookingCategory::LecturerInvoice,
            TaxRule::Standard19,
        );
        assert_eq!(lec_03.account, "3100");
        assert_eq!(lec_03.contra_account, "70000");
        assert_eq!(lec_03.bu_key, "9");

        assert_eq!(
            account_mapping(
                ChartOfAccounts::Skr03,
                BookingCategory::ExpenseTravel,
                TaxRule::Standard19,
            )
            .account,
            "4660"
        );
        assert_eq!(
            account_mapping(
                ChartOfAccounts::Skr03,
                BookingCategory::ExpenseMeals,
                TaxRule::Standard19,
            )
            .account,
            "4664"
        );
        assert_eq!(
            account_mapping(
                ChartOfAccounts::Skr03,
                BookingCategory::ExpenseLodging,
                TaxRule::Reduced7,
            )
            .account,
            "4666"
        );
        assert_eq!(
            account_mapping(
                ChartOfAccounts::Skr03,
                BookingCategory::ExpenseGeneral,
                TaxRule::Standard19,
            )
            .account,
            "4980"
        );
        assert_eq!(
            account_mapping(
                ChartOfAccounts::Skr03,
                BookingCategory::Bank,
                TaxRule::Standard19,
            )
            .account,
            "1200"
        );

        let inv_19_04 = account_mapping(
            ChartOfAccounts::Skr04,
            BookingCategory::CustomerInvoice,
            TaxRule::Standard19,
        );
        assert_eq!(inv_19_04.account, "4400");
        assert_eq!(inv_19_04.contra_account, "10000");
        assert_eq!(inv_19_04.bu_key, "3");

        assert_eq!(
            account_mapping(
                ChartOfAccounts::Skr04,
                BookingCategory::CustomerInvoice,
                TaxRule::Reduced7,
            )
            .account,
            "4300"
        );
        assert_eq!(
            account_mapping(
                ChartOfAccounts::Skr04,
                BookingCategory::CustomerInvoice,
                TaxRule::EducationExempt4_21,
            )
            .account,
            "4100"
        );
        assert_eq!(
            account_mapping(
                ChartOfAccounts::Skr04,
                BookingCategory::CustomerInvoice,
                TaxRule::ReverseCharge13b,
            )
            .account,
            "4337"
        );
        assert_eq!(
            account_mapping(
                ChartOfAccounts::Skr04,
                BookingCategory::CustomerCreditNote,
                TaxRule::Standard19,
            )
            .account,
            "4736"
        );
        assert_eq!(
            account_mapping(
                ChartOfAccounts::Skr04,
                BookingCategory::LecturerInvoice,
                TaxRule::Standard19,
            )
            .account,
            "5900"
        );
        assert_eq!(
            account_mapping(
                ChartOfAccounts::Skr04,
                BookingCategory::ExpenseTravel,
                TaxRule::Standard19,
            )
            .account,
            "6650"
        );
        assert_eq!(
            account_mapping(
                ChartOfAccounts::Skr04,
                BookingCategory::ExpenseMeals,
                TaxRule::Standard19,
            )
            .account,
            "6660"
        );
        assert_eq!(
            account_mapping(
                ChartOfAccounts::Skr04,
                BookingCategory::ExpenseLodging,
                TaxRule::Reduced7,
            )
            .account,
            "6664"
        );
        assert_eq!(
            account_mapping(
                ChartOfAccounts::Skr04,
                BookingCategory::ExpenseGeneral,
                TaxRule::Standard19,
            )
            .account,
            "6800"
        );
        assert_eq!(
            account_mapping(
                ChartOfAccounts::Skr04,
                BookingCategory::Bank,
                TaxRule::Standard19,
            )
            .account,
            "1800"
        );
        assert_eq!(
            account_mapping(
                ChartOfAccounts::Skr04,
                BookingCategory::CustomerPayment,
                TaxRule::Standard19,
            )
            .account,
            "1800"
        );
    }

    #[test]
    fn validates_eu_vat_ids() {
        assert!(is_valid_eu_vat_id("DE123456789"));
        assert!(is_valid_eu_vat_id("  ATU12345678  "));
        assert!(is_valid_eu_vat_id("FRXX999999999"));
        assert!(is_valid_eu_vat_id("NL123456789B01"));
        assert!(is_valid_eu_vat_id("DE12"));
        assert!(is_valid_eu_vat_id("DE123456789012"));

        assert!(!is_valid_eu_vat_id(""));
        assert!(!is_valid_eu_vat_id("DE1"));
        assert!(!is_valid_eu_vat_id("DE1234567890123"));
        assert!(!is_valid_eu_vat_id("de123456789"));
        assert!(!is_valid_eu_vat_id("D1123456789"));
        assert!(!is_valid_eu_vat_id("DE-123456789"));
        assert!(!is_valid_eu_vat_id("DE 123456789"));
    }

    #[test]
    fn serde_round_trips_enums_in_snake_case() -> Result<(), serde_json::Error> {
        let chart_json = serde_json::to_string(&ChartOfAccounts::Skr03)?;
        assert_eq!(chart_json, "\"skr03\"");
        assert_eq!(
            serde_json::from_str::<ChartOfAccounts>("\"skr04\"")?,
            ChartOfAccounts::Skr04
        );

        let rule_json = serde_json::to_string(&TaxRule::EducationExempt4_21)?;
        assert_eq!(
            serde_json::from_str::<TaxRule>(&rule_json)?,
            TaxRule::EducationExempt4_21
        );

        let cat_json = serde_json::to_string(&BookingCategory::LecturerInvoice)?;
        assert_eq!(cat_json, "\"lecturer_invoice\"");
        assert_eq!(
            serde_json::from_str::<BookingCategory>(&cat_json)?,
            BookingCategory::LecturerInvoice
        );
        Ok(())
    }
}
