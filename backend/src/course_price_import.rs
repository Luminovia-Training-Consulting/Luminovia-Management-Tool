//! Pure decision rules for importing internal customer prices on course JSON.
//!
//! The Rust command adapter provides actor permissions, schedule and assignment
//! evidence within one serializable transaction. These decisions perform no I/O.

/// JSON property state. A missing price is different from explicit JSON null:
/// SQL's `offer->'internal_customer_price'` returns SQL NULL only when absent,
/// while JSON null is a present non-number and is rejected.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Property<T> {
    Missing,
    Null,
    Value(T),
}

/// Exact decimal number represented as an integer coefficient and decimal
/// scale (`coefficient / 10^scale`). It intentionally uses no floating point.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Decimal {
    coefficient: i128,
    scale: u32,
}

impl Decimal {
    const fn new(coefficient: i128, scale: u32) -> Self {
        Self { coefficient, scale }
    }

    /// Parse one JSON numeric token as exact decimal and normalize trailing
    /// zeroes before bounded conversion. No rounding or floating point occurs.
    /// PostgreSQL numeric's input bounds are preserved: at most 131072 digits
    /// before and 16383 digits after the decimal point (after exponent shift).
    pub fn parse_json_numeric(token: &str) -> Result<Self, ImportError> {
        const MAX_INTEGER_DIGITS: usize = 131_072;
        const MAX_SCALE: usize = 16_383;

        let (negative, unsigned) = match token.strip_prefix('-') {
            Some(rest) => (true, rest),
            None => (false, token),
        };
        if unsigned.is_empty() {
            return Err(ImportError::InvalidPrice);
        }
        let (mantissa, exponent) = match unsigned.find(['e', 'E']) {
            Some(index) => {
                let exponent_token = &unsigned[index + 1..];
                if exponent_token.contains('e') || exponent_token.contains('E') {
                    return Err(ImportError::InvalidPrice);
                }
                let exponent = exponent_token
                    .parse::<i64>()
                    .map_err(|_| ImportError::InvalidPrice)?;
                (&unsigned[..index], exponent)
            }
            None => (unsigned, 0),
        };
        let mut pieces = mantissa.split('.');
        let integer = pieces.next().ok_or(ImportError::InvalidPrice)?;
        let fraction = pieces.next().unwrap_or("");
        if pieces.next().is_some()
            || integer.is_empty()
            || !integer.bytes().all(|b| b.is_ascii_digit())
            || (integer.len() > 1 && integer.starts_with('0'))
            || (mantissa.contains('.')
                && (fraction.is_empty() || !fraction.bytes().all(|b| b.is_ascii_digit())))
        {
            return Err(ImportError::InvalidPrice);
        }
        let shifted_scale = i64::try_from(fraction.len())
            .map_err(|_| ImportError::InvalidPrice)?
            .checked_sub(exponent)
            .ok_or(ImportError::InvalidPrice)?;
        let scale = shifted_scale.max(0);
        if usize::try_from(scale).map_err(|_| ImportError::InvalidPrice)? > MAX_SCALE {
            return Err(ImportError::InvalidPrice);
        }
        // Only fractional zeroes can be removed. Integer place values must
        // survive normalization even when the mantissa ends in zeroes.
        let digits = integer.bytes().chain(fraction.bytes());
        let Some(first) = digits.clone().position(|digit| digit != b'0') else {
            return Ok(Self::new(0, 0));
        };
        let digits = digits.skip(first);
        let count = integer.len() + fraction.len() - first;
        let integer_places = i64::try_from(count)
            .map_err(|_| ImportError::InvalidPrice)?
            .checked_sub(shifted_scale)
            .ok_or(ImportError::InvalidPrice)?;
        if integer_places > MAX_INTEGER_DIGITS as i64 {
            return Err(ImportError::InvalidPrice);
        }
        let trailing = integer
            .bytes()
            .chain(fraction.bytes())
            .rev()
            .take_while(|digit| *digit == b'0')
            .count();
        let removed = trailing.min(scale as usize);
        let normalized_scale = scale as usize - removed;
        let mut coefficient = 0_i128;
        for digit in digits.take(count - removed) {
            coefficient = coefficient
                .checked_mul(10)
                .and_then(|v| v.checked_add(i128::from(digit - b'0')))
                .ok_or(ImportError::InvalidPrice)?;
        }
        if shifted_scale < 0 {
            let places = u32::try_from(-shifted_scale).map_err(|_| ImportError::InvalidPrice)?;
            coefficient = coefficient
                .checked_mul(
                    10_i128
                        .checked_pow(places)
                        .ok_or(ImportError::InvalidPrice)?,
                )
                .ok_or(ImportError::InvalidPrice)?;
        }
        if negative {
            coefficient = -coefficient;
        }
        Ok(Self::new(coefficient, normalized_scale as u32))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Permissions {
    pub finance_manage: bool,
    pub finance_gross_read: bool,
}

/// A present JSON value that is either numeric or has the wrong JSON type.
/// The JSON adapter must preserve the distinction so a string such as `"12"`
/// is not accepted as a number. Numeric tokens must be passed to
/// `Decimal::parse_json_numeric`, which bounds and normalizes them exactly.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PriceValue<'a> {
    /// Keep the source token until `decide_import` has checked command and
    /// structural shape, matching SQL's validation order for batch requests.
    NumberToken(&'a str),
    NonNumeric,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImportCommand {
    Single,
    Batch { create_copy: Property<bool> },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Audience {
    Company,
    Other,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Publication {
    Published,
    Recorded,
    Other,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CandidateMatches {
    /// Both run and job arrays are empty: create the new course and job.
    None,
    /// Exactly one candidate remains after filtering for the confirmed
    /// assignee; the candidate projection also contains its matching run.
    SingleJob,
    /// The selected job and run occur in the candidate projection. Other
    /// candidates may exist because selection makes the intended target clear.
    IncludesSelectedJob,
    /// Any ambiguous, partial, duplicate, or wrong-kind match.
    Invalid,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TargetSelection {
    Automatic,
    Explicit,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExistingJobStatus {
    Filled,
    Published,
    Other,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ExistingTarget {
    pub internal_company_job: bool,
    pub can_read_job: bool,
    pub currency_eur: bool,
    pub status: ExistingJobStatus,
    pub run_organisation_matches: bool,
    pub run_not_archived: bool,
    pub template_title_matches_trimmed_case_insensitive: bool,
    pub job_title_matches_trimmed_case_insensitive: bool,
    pub confirmed_claim_for_assignee: bool,
    pub claim_total_is_zero: bool,
    pub no_other_confirmed_claim: bool,
    pub unreleased_schedule_exactly_matches: bool,
    /// Explicit selection may staff an open published target only through
    /// ordinary assignment eligibility. `quote_is_present` accepts a zero fee.
    pub ordinarily_assignable: bool,
    pub quote_is_present: bool,
    pub no_confirmed_claim_exists: bool,
    pub capacity_is_one: bool,
    pub total_amount_is_zero: bool,
    pub assignee_account_id_present: bool,
    pub no_started_session: bool,
    /// Post-mutation invariants verified before the price write is allowed.
    pub assignment_confirmed: bool,
    pub assigned_claim_total_is_zero: bool,
    pub no_other_assigned_claim: bool,
    pub assigned_schedule_exactly_matches: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ImportInput<'a> {
    pub command: ImportCommand,
    pub price: Property<PriceValue<'a>>,
    pub publish: bool,
    pub linked_course: bool,
    pub audience: Audience,
    pub publication: Publication,
    /// SQL requires an object, not merely a resolved lecturer identifier.
    pub assignee_is_object: bool,
    /// `pricing` and `training_components` accept missing or JSON null only.
    pub pricing: Property<()>,
    pub training_components: Property<()>,
    pub permissions: Permissions,
    pub matches: CandidateMatches,
    pub selection: TargetSelection,
    pub existing_target: Option<ExistingTarget>,
    pub materials_are_empty: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImportDecision {
    /// The price property was omitted, so ordinary import behavior applies.
    Unpriced,
    /// Create a new internal course job and save the price atomically in the same transaction.
    CreateAndPrice {
        amount_cents: u32,
        create_copy: bool,
    },
    /// Reuse the one qualifying unchanged target and save its price in the same transaction.
    PriceExisting { amount_cents: u32 },
    /// Persist the verified assignment and price atomically.
    AssignAndPriceExisting { amount_cents: u32 },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImportError {
    InvalidPrice,
    InvalidCommand,
    MissingPermission,
    ExistingMatchConflict,
}

fn power_of_ten(scale: u32) -> Option<i128> {
    let mut value = 1_i128;
    for _ in 0..scale {
        value = value.checked_mul(10)?;
    }
    Some(value)
}

/// Match PostgreSQL numeric bounds and `numeric = round(numeric, 2)` exactly.
fn amount_cents(amount: Decimal) -> Result<u32, ImportError> {
    let cents = if amount.scale > 2 {
        let divisor = power_of_ten(amount.scale - 2).ok_or(ImportError::InvalidPrice)?;
        if amount.coefficient % divisor != 0 {
            return Err(ImportError::InvalidPrice);
        }
        amount.coefficient / divisor
    } else {
        let multiplier = power_of_ten(2 - amount.scale).ok_or(ImportError::InvalidPrice)?;
        amount
            .coefficient
            .checked_mul(multiplier)
            .ok_or(ImportError::InvalidPrice)?
    };
    if !(1..=100_000_000).contains(&cents) {
        return Err(ImportError::InvalidPrice);
    }
    u32::try_from(cents).map_err(|_| ImportError::InvalidPrice)
}

fn null_or_missing<T>(property: Property<T>) -> bool {
    matches!(property, Property::Missing | Property::Null)
}

/// Decide whether an import creates/copies a priced job or selects one exact
/// existing target. The command must roll back if any check fails.
pub fn decide_import(input: ImportInput<'_>) -> Result<ImportDecision, ImportError> {
    // The public wrapper routes unpriced batches through duplicate review
    // and calls the inner command with create_copy=false.
    let create_copy = match input.command {
        ImportCommand::Single => false,
        ImportCommand::Batch {
            create_copy: Property::Value(value),
        } => value,
        ImportCommand::Batch {
            create_copy: Property::Missing | Property::Null,
        } => {
            return Err(ImportError::InvalidCommand);
        }
    };
    if input.selection == TargetSelection::Explicit
        && (create_copy || matches!(input.price, Property::Missing))
    {
        return Err(ImportError::InvalidCommand);
    }
    if matches!(input.price, Property::Missing) {
        return Ok(ImportDecision::Unpriced);
    }
    if !input.publish
        || !input.linked_course
        || input.audience != Audience::Company
        || !matches!(
            input.publication,
            Publication::Published | Publication::Recorded
        )
        || !input.assignee_is_object
        || !null_or_missing(input.pricing)
        || !null_or_missing(input.training_components)
        || !matches!(input.price, Property::Value(PriceValue::NumberToken(_)))
    {
        return Err(ImportError::InvalidCommand);
    }
    let Property::Value(PriceValue::NumberToken(token)) = input.price else {
        return Err(ImportError::InvalidCommand);
    };
    let amount = amount_cents(Decimal::parse_json_numeric(token)?)?;
    if !input.permissions.finance_manage || !input.permissions.finance_gross_read {
        return Err(ImportError::MissingPermission);
    }
    // Resolve candidates only after validating the price and finance grants.
    let target_required = !create_copy
        && (input.selection == TargetSelection::Explicit
            || input.matches != CandidateMatches::None);
    if (!create_copy
        && input.selection == TargetSelection::Automatic
        && matches!(
            input.matches,
            CandidateMatches::Invalid | CandidateMatches::IncludesSelectedJob
        ))
        || (input.selection == TargetSelection::Explicit
            && !create_copy
            && input.matches != CandidateMatches::IncludesSelectedJob)
    {
        return Err(ImportError::ExistingMatchConflict);
    }
    let target = if target_required {
        Some(
            input
                .existing_target
                .ok_or(ImportError::ExistingMatchConflict)?,
        )
    } else {
        None
    };
    let Some(target) = target else {
        return Ok(ImportDecision::CreateAndPrice {
            amount_cents: amount,
            create_copy,
        });
    };
    if !target.internal_company_job
        || !target.can_read_job
        || !target.currency_eur
        || !target.run_organisation_matches
        || !target.run_not_archived
        || !target.template_title_matches_trimmed_case_insensitive
        || !target.job_title_matches_trimmed_case_insensitive
        || !input.materials_are_empty
    {
        return Err(ImportError::ExistingMatchConflict);
    }
    match (input.selection, target.status) {
        (_, ExistingJobStatus::Filled)
            if target.confirmed_claim_for_assignee
                && target.claim_total_is_zero
                && target.no_other_confirmed_claim
                && target.unreleased_schedule_exactly_matches =>
        {
            Ok(ImportDecision::PriceExisting {
                amount_cents: amount,
            })
        }
        (TargetSelection::Explicit, ExistingJobStatus::Published)
            if input.publication == Publication::Published
                && !target.confirmed_claim_for_assignee
                && target.no_confirmed_claim_exists
                && target.ordinarily_assignable
                && target.quote_is_present
                && target.capacity_is_one
                && target.total_amount_is_zero
                && target.assignee_account_id_present
                && target.no_started_session
                && target.assignment_confirmed
                && target.assigned_claim_total_is_zero
                && target.no_other_assigned_claim
                && target.assigned_schedule_exactly_matches =>
        {
            Ok(ImportDecision::AssignAndPriceExisting {
                amount_cents: amount,
            })
        }
        _ => Err(ImportError::ExistingMatchConflict),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ExportInput {
    pub linked_course: bool,
    pub internal_company_job: bool,
    pub currency_eur: bool,
    pub assignee_property_present: bool,
    pub publication: Publication,
    pub permissions: Permissions,
    pub can_read_job: bool,
    /// A JSON null amount is stripped from the exported object just like SQL NULL.
    pub stored_amount: Property<Decimal>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExportPrice {
    Omit,
    Include { amount_cents: u32 },
}

/// Return the optional import-compatible price projection for a course export.
pub fn export_price(input: ExportInput) -> Result<ExportPrice, ImportError> {
    if !input.linked_course
        || !input.internal_company_job
        || !input.currency_eur
        || !input.assignee_property_present
        || !matches!(
            input.publication,
            Publication::Published | Publication::Recorded
        )
        || !input.permissions.finance_manage
        || !input.permissions.finance_gross_read
        || !input.can_read_job
    {
        return Ok(ExportPrice::Omit);
    }
    match input.stored_amount {
        Property::Missing | Property::Null => Ok(ExportPrice::Omit),
        Property::Value(amount) => Ok(ExportPrice::Include {
            amount_cents: amount_cents(amount)?,
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PERMISSIONS: Permissions = Permissions {
        finance_manage: true,
        finance_gross_read: true,
    };
    const TARGET: ExistingTarget = ExistingTarget {
        internal_company_job: true,
        can_read_job: true,
        currency_eur: true,
        status: ExistingJobStatus::Filled,
        run_organisation_matches: true,
        run_not_archived: true,
        template_title_matches_trimmed_case_insensitive: true,
        job_title_matches_trimmed_case_insensitive: true,
        confirmed_claim_for_assignee: true,
        claim_total_is_zero: true,
        no_other_confirmed_claim: true,
        unreleased_schedule_exactly_matches: true,
        ordinarily_assignable: true,
        quote_is_present: true,
        no_confirmed_claim_exists: true,
        capacity_is_one: true,
        total_amount_is_zero: true,
        assignee_account_id_present: true,
        no_started_session: true,
        assignment_confirmed: true,
        assigned_claim_total_is_zero: true,
        no_other_assigned_claim: true,
        assigned_schedule_exactly_matches: true,
    };

    fn input<'a>(price: Property<PriceValue<'a>>) -> ImportInput<'a> {
        ImportInput {
            command: ImportCommand::Single,
            price,
            publish: true,
            linked_course: true,
            audience: Audience::Company,
            publication: Publication::Published,
            assignee_is_object: true,
            pricing: Property::Missing,
            training_components: Property::Missing,
            permissions: PERMISSIONS,
            matches: CandidateMatches::None,
            selection: TargetSelection::Automatic,
            existing_target: None,
            materials_are_empty: true,
        }
    }

    #[test]
    fn money_preserves_integer_zeroes_across_fraction_and_exponent_forms() {
        for (raw, cents) in [
            ("100", 10000),
            ("100.00", 10000),
            ("1e2", 10000),
            ("1000e-1", 10000),
            ("10.0e1", 10000),
            ("10.10", 1010),
            ("1000000.00", 100000000),
            ("0.010", 1),
        ] {
            assert_eq!(
                amount_cents(Decimal::parse_json_numeric(raw).unwrap()),
                Ok(cents),
                "{raw}"
            );
        }
        for raw in ["10000000", "1000000.01", "0.001", "0", "-100"] {
            assert!(
                Decimal::parse_json_numeric(raw)
                    .and_then(amount_cents)
                    .is_err(),
                "{raw}"
            );
        }
    }

    #[test]
    fn price_presence_preserves_missing_and_json_null_distinction() {
        let mut missing = input(Property::Missing);
        missing.selection = TargetSelection::Explicit;
        assert_eq!(decide_import(missing), Err(ImportError::InvalidCommand));
        missing.selection = TargetSelection::Automatic;
        missing.command = ImportCommand::Batch {
            create_copy: Property::Null,
        };
        assert_eq!(decide_import(missing), Err(ImportError::InvalidCommand));
        missing.command = ImportCommand::Batch {
            create_copy: Property::Value(true),
        };
        assert_eq!(decide_import(missing), Ok(ImportDecision::Unpriced));
        assert_eq!(
            decide_import(input(Property::Missing)),
            Ok(ImportDecision::Unpriced)
        );
        assert_eq!(
            decide_import(input(Property::Null)),
            Err(ImportError::InvalidCommand)
        );
    }

    #[test]
    fn exact_decimal_boundaries_accept_cent_values_and_reject_fractional_cent() {
        assert_eq!(amount_cents(Decimal::new(1, 2)), Ok(1), "minimum is €0.01");
        assert_eq!(amount_cents(Decimal::new(1_000_000, 0)), Ok(100_000_000));
        assert_eq!(
            amount_cents(Decimal::new(1_000_000_000, 3)),
            Ok(100_000_000)
        );
        assert_eq!(
            amount_cents(Decimal::new(1_001, 3)),
            Err(ImportError::InvalidPrice)
        );
        assert_eq!(
            amount_cents(Decimal::new(0, 2)),
            Err(ImportError::InvalidPrice)
        );
        assert_eq!(
            amount_cents(Decimal::new(1_000_001, 0)),
            Err(ImportError::InvalidPrice)
        );
        assert_eq!(
            amount_cents(Decimal::new(-1, 2)),
            Err(ImportError::InvalidPrice)
        );
    }

    #[test]
    fn numeric_lexeme_normalizes_long_zero_tails_before_bounded_conversion() {
        let padded =
            Decimal::parse_json_numeric("0.01000000000000000000000000000000000000000").unwrap();
        assert_eq!(padded, Decimal::new(1, 2));
        assert_eq!(amount_cents(padded), Ok(1));
        assert_eq!(
            decide_import(input(Property::Value(PriceValue::NumberToken(
                "0.01000000000000000000000000000000000000000",
            )))),
            Ok(ImportDecision::CreateAndPrice {
                amount_cents: 1,
                create_copy: false
            })
        );

        // A non-zero digit beyond the cent precision is retained, never rounded.
        assert_eq!(
            Decimal::parse_json_numeric("0.01000000000000000000000000000000000000001"),
            Err(ImportError::InvalidPrice)
        );
    }

    #[test]
    fn numeric_lexeme_exponents_are_exact_and_postgres_bounds_are_enforced() {
        assert_eq!(
            amount_cents(Decimal::parse_json_numeric("1e-2").unwrap()),
            Ok(1)
        );
        assert_eq!(
            amount_cents(Decimal::parse_json_numeric("1.2300e1").unwrap()),
            Ok(1_230)
        );
        assert_eq!(
            amount_cents(Decimal::parse_json_numeric("1e2").unwrap()),
            Ok(10_000)
        );
        assert_eq!(
            Decimal::parse_json_numeric("1e131072"),
            Err(ImportError::InvalidPrice)
        );
        assert_eq!(
            Decimal::parse_json_numeric("1e-16384"),
            Err(ImportError::InvalidPrice)
        );
        assert_eq!(
            Decimal::parse_json_numeric("01.00"),
            Err(ImportError::InvalidPrice)
        );
    }

    #[test]
    fn no_match_creates_priced_job_and_explicit_copy_is_supported() {
        assert_eq!(
            decide_import(input(Property::Value(PriceValue::NumberToken("123.45")))),
            Ok(ImportDecision::CreateAndPrice {
                amount_cents: 12_345,
                create_copy: false
            })
        );
        let mut bad = input(Property::Value(PriceValue::NumberToken("0.01")));
        bad.command = ImportCommand::Batch {
            create_copy: Property::Value(true),
        };
        bad.matches = CandidateMatches::Invalid;
        assert_eq!(
            decide_import(bad),
            Ok(ImportDecision::CreateAndPrice {
                amount_cents: 1,
                create_copy: true
            })
        );
        bad.command = ImportCommand::Batch {
            create_copy: Property::Missing,
        };
        assert_eq!(decide_import(bad), Err(ImportError::InvalidCommand));
    }

    #[test]
    fn one_exact_existing_target_can_be_priced_without_materials() {
        let mut valid = input(Property::Value(PriceValue::NumberToken("200.00")));
        valid.matches = CandidateMatches::SingleJob;
        valid.existing_target = Some(TARGET);
        assert_eq!(
            decide_import(valid),
            Ok(ImportDecision::PriceExisting {
                amount_cents: 20_000
            })
        );
        valid.materials_are_empty = false;
        assert_eq!(
            decide_import(valid),
            Err(ImportError::ExistingMatchConflict)
        );
    }

    #[test]
    fn explicitly_selected_published_target_requires_normal_eligibility_and_allows_zero_quote() {
        let mut request = input(Property::Value(PriceValue::NumberToken("5.00")));
        request.selection = TargetSelection::Explicit;
        request.matches = CandidateMatches::IncludesSelectedJob;
        request.existing_target = Some(ExistingTarget {
            status: ExistingJobStatus::Published,
            confirmed_claim_for_assignee: false,
            ..TARGET
        });
        assert_eq!(
            decide_import(request),
            Ok(ImportDecision::AssignAndPriceExisting { amount_cents: 500 })
        );

        for field in 0..11 {
            let mut target = ExistingTarget {
                status: ExistingJobStatus::Published,
                confirmed_claim_for_assignee: false,
                ..TARGET
            };
            match field {
                0 => target.ordinarily_assignable = false,
                1 => target.quote_is_present = false,
                2 => target.no_confirmed_claim_exists = false,
                3 => target.capacity_is_one = false,
                4 => target.total_amount_is_zero = false,
                5 => target.assignee_account_id_present = false,
                6 => target.no_started_session = false,
                7 => target.assignment_confirmed = false,
                8 => target.assigned_claim_total_is_zero = false,
                9 => target.no_other_assigned_claim = false,
                _ => target.assigned_schedule_exactly_matches = false,
            }
            request.existing_target = Some(target);
            assert_eq!(
                decide_import(request),
                Err(ImportError::ExistingMatchConflict)
            );
        }
    }

    #[test]
    fn explicit_selection_requires_projected_identity_and_copy_is_distinct_from_reuse() {
        let mut request = input(Property::Value(PriceValue::NumberToken("1.00")));
        request.selection = TargetSelection::Explicit;
        request.matches = CandidateMatches::SingleJob;
        request.existing_target = Some(TARGET);
        assert_eq!(
            decide_import(request),
            Err(ImportError::ExistingMatchConflict)
        );

        request.command = ImportCommand::Batch {
            create_copy: Property::Value(true),
        };
        request.matches = CandidateMatches::Invalid;
        assert_eq!(decide_import(request), Err(ImportError::InvalidCommand));

        request.selection = TargetSelection::Automatic;
        assert_eq!(
            decide_import(request),
            Ok(ImportDecision::CreateAndPrice {
                amount_cents: 100,
                create_copy: true
            })
        );
    }

    #[test]
    fn invalid_price_and_permissions_precede_candidate_conflicts() {
        let mut request = input(Property::Value(PriceValue::NumberToken("not-a-number")));
        request.matches = CandidateMatches::Invalid;
        assert_eq!(decide_import(request), Err(ImportError::InvalidPrice));
        request.price = Property::Value(PriceValue::NumberToken("7.50"));
        request.permissions.finance_manage = false;
        assert_eq!(decide_import(request), Err(ImportError::MissingPermission));
        request.permissions.finance_manage = true;
        assert_eq!(
            decide_import(request),
            Err(ImportError::ExistingMatchConflict)
        );
    }

    #[test]
    fn existing_target_rejects_each_material_identity_or_state_mismatch() {
        for field in 0..12 {
            let mut target = TARGET;
            match field {
                0 => target.internal_company_job = false,
                1 => target.can_read_job = false,
                2 => target.currency_eur = false,
                3 => target.status = ExistingJobStatus::Other,
                4 => target.run_organisation_matches = false,
                5 => target.run_not_archived = false,
                6 => target.template_title_matches_trimmed_case_insensitive = false,
                7 => target.job_title_matches_trimmed_case_insensitive = false,
                8 => target.confirmed_claim_for_assignee = false,
                9 => target.claim_total_is_zero = false,
                10 => target.no_other_confirmed_claim = false,
                _ => target.unreleased_schedule_exactly_matches = false,
            }
            let mut request = input(Property::Value(PriceValue::NumberToken("1.00")));
            request.matches = CandidateMatches::SingleJob;
            request.existing_target = Some(target);
            assert_eq!(
                decide_import(request),
                Err(ImportError::ExistingMatchConflict)
            );
        }
    }

    #[test]
    fn partial_duplicate_wrong_kind_and_missing_target_conflict() {
        let mut request = input(Property::Value(PriceValue::NumberToken("1.00")));
        request.matches = CandidateMatches::Invalid;
        assert_eq!(
            decide_import(request),
            Err(ImportError::ExistingMatchConflict)
        );
        request.matches = CandidateMatches::SingleJob;
        assert_eq!(
            decide_import(request),
            Err(ImportError::ExistingMatchConflict)
        );
    }

    #[test]
    fn finance_requires_both_permissions_and_command_shape_is_strict() {
        let mut request = input(Property::Value(PriceValue::NumberToken("1.00")));
        request.permissions.finance_manage = false;
        assert_eq!(decide_import(request), Err(ImportError::MissingPermission));
        request.permissions = Permissions {
            finance_manage: true,
            finance_gross_read: false,
        };
        assert_eq!(decide_import(request), Err(ImportError::MissingPermission));
        request.permissions = PERMISSIONS;
        request.publish = false;
        assert_eq!(decide_import(request), Err(ImportError::InvalidCommand));
        request.publish = true;
        request.audience = Audience::Other;
        assert_eq!(decide_import(request), Err(ImportError::InvalidCommand));
        request.audience = Audience::Company;
        request.publication = Publication::Other;
        assert_eq!(decide_import(request), Err(ImportError::InvalidCommand));
        request.publication = Publication::Recorded;
        request.pricing = Property::Value(());
        assert_eq!(decide_import(request), Err(ImportError::InvalidCommand));
        request.pricing = Property::Missing;
        request.training_components = Property::Value(());
        assert_eq!(decide_import(request), Err(ImportError::InvalidCommand));
        request.training_components = Property::Missing;
        request.publish = false;
        // This valid PostgreSQL numeric token exceeds i128 before normalization;
        // structural validation still takes precedence.
        request.price = Property::Value(PriceValue::NumberToken(
            "1.2345678901234567890123456789012345678901",
        ));
        assert_eq!(decide_import(request), Err(ImportError::InvalidCommand));
    }

    #[test]
    fn single_command_and_batch_price_validation_preserve_precedence() {
        let mut single = input(Property::Value(PriceValue::NumberToken("1.00")));
        single.command = ImportCommand::Single;
        assert_eq!(
            decide_import(single),
            Ok(ImportDecision::CreateAndPrice {
                amount_cents: 100,
                create_copy: false
            })
        );
        let mut batch = single;
        batch.command = ImportCommand::Batch {
            create_copy: Property::Value(true),
        };
        batch.price = Property::Value(PriceValue::NumberToken(
            "1.2345678901234567890123456789012345678901",
        ));
        assert_eq!(decide_import(batch), Err(ImportError::InvalidPrice));
        batch.selection = TargetSelection::Explicit;
        assert_eq!(decide_import(batch), Err(ImportError::InvalidCommand));
    }

    #[test]
    fn nonnumeric_present_price_is_rejected_as_wrong_json_type() {
        assert_eq!(
            decide_import(input(Property::Value(PriceValue::NonNumeric))),
            Err(ImportError::InvalidCommand)
        );
    }

    #[test]
    fn very_high_scale_reduces_before_multiplication_without_precision_loss() {
        assert_eq!(
            amount_cents(Decimal::new(
                100_000_000_000_000_000_000_000_000_000_000_000_000,
                38
            )),
            Ok(100)
        );
    }

    #[test]
    fn export_projection_requires_full_visibility_and_permission_parity() {
        let base = ExportInput {
            linked_course: true,
            internal_company_job: true,
            currency_eur: true,
            assignee_property_present: true,
            publication: Publication::Published,
            permissions: PERMISSIONS,
            can_read_job: true,
            stored_amount: Property::Value(Decimal::new(12_345, 2)),
        };
        assert_eq!(
            export_price(base),
            Ok(ExportPrice::Include {
                amount_cents: 12_345
            })
        );
        for field in 0..7 {
            let mut request = base;
            match field {
                0 => request.linked_course = false,
                1 => request.internal_company_job = false,
                2 => request.currency_eur = false,
                3 => request.assignee_property_present = false,
                4 => request.publication = Publication::Other,
                5 => request.permissions.finance_gross_read = false,
                _ => request.can_read_job = false,
            }
            assert_eq!(export_price(request), Ok(ExportPrice::Omit));
        }
        assert_eq!(
            export_price(ExportInput {
                stored_amount: Property::Null,
                ..base
            }),
            Ok(ExportPrice::Omit)
        );
    }
}
