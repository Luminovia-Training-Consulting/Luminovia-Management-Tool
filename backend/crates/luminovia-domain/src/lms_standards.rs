//! Pure domain rules for SCORM 2004 (`API_1484_11`), cmi5 LRS launches and
//! statements, video lesson progress evaluation, and drip-unlock scheduling.

use jiff::Span;
use jiff::civil::Date;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::identifiers::is_uuid_any_case;

/// Maximum character count permitted by SCORM 2004 for `cmi.location`.
pub const SCORM_MAX_LOCATION_CHARS: usize = 1000;

/// Maximum byte length permitted by SCORM 2004 4th Edition for `cmi.suspend_data`.
pub const SCORM_MAX_SUSPEND_DATA_BYTES: usize = 65_536;

/// Minimum supported video playback speed in hundredths (0.25x).
pub const MIN_PLAYBACK_RATE_HUNDREDTHS: u16 = 25;

/// Maximum supported video playback speed in hundredths (4.00x).
pub const MAX_PLAYBACK_RATE_HUNDREDTHS: u16 = 400;

/// Percentage threshold at which a video lesson automatically completes.
pub const AUTO_COMPLETE_WATCH_PERCENT: u8 = 90;

// IEEE 1484.11.1 / SCORM 2004 RTE §4.1.1.7 duration conversion constants (in centiseconds).
const CS_PER_SECOND: u64 = 100;
const CS_PER_MINUTE: u64 = 60 * CS_PER_SECOND;
const CS_PER_HOUR: u64 = 3_600 * CS_PER_SECOND;
const CS_PER_DAY: u64 = 86_400 * CS_PER_SECOND;
const CS_PER_WEEK: u64 = 7 * CS_PER_DAY;
/// SCORM 2004 defines a month as 365.25 / 12 days (2,629,800 seconds).
const CS_PER_MONTH: u64 = 2_629_800 * CS_PER_SECOND;
/// SCORM 2004 defines a year as 365.25 days (31,557,600 seconds).
const CS_PER_YEAR: u64 = 31_557_600 * CS_PER_SECOND;

/// Validation error returned by LMS standards domain helpers.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum LmsStandardError {
    #[error("invalid ISO-8601 duration")]
    InvalidDuration,
    #[error("ISO-8601 duration overflows centiseconds")]
    DurationOverflow,
    #[error("invalid SCORM completion status: {0}")]
    InvalidCompletionStatus(String),
    #[error("invalid SCORM success status: {0}")]
    InvalidSuccessStatus(String),
    #[error("{0} must be finite and within its valid range")]
    ScoreOutOfRange(&'static str),
    #[error("score_min must not exceed score_max")]
    InvalidScoreBounds,
    #[error("progress_measure must be finite and within 0.0..=1.0")]
    ProgressMeasureOutOfRange,
    #[error("SCORM location exceeds 1000 characters")]
    LocationTooLong,
    #[error("SCORM suspend_data exceeds 65536 bytes")]
    SuspendDataTooLong,
    #[error("invalid URL for {0}")]
    InvalidUrl(&'static str),
    #[error("field {0} must not be empty")]
    EmptyField(&'static str),
    #[error("field {0} must be a valid UUID")]
    InvalidUuid(&'static str),
    #[error("actor_json must be a valid JSON object")]
    InvalidActorJson,
    #[error("mastery_score must be finite and within 0.0..=1.0")]
    MasteryScoreOutOfRange,
    #[error("unknown cmi5 verb IRI: {0}")]
    UnknownCmi5Verb(String),
    #[error("playback_rate_hundredths {0} must be within 25..=400")]
    InvalidPlaybackRate(u16),
    #[error("invalid ISO date for {0}")]
    InvalidDate(&'static str),
    #[error("date calculation overflow")]
    DateOverflow,
}

/// Normalized SCORM 2004 `cmi.completion_status` value.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Scorm2004CompletionStatus {
    Completed,
    Incomplete,
    NotAttempted,
    #[default]
    Unknown,
}

impl Scorm2004CompletionStatus {
    /// Parses a SCORM 2004 completion status token, accepting both
    /// `"not attempted"` and `"not_attempted"`.
    pub fn parse(raw: &str) -> Result<Self, LmsStandardError> {
        match raw.trim() {
            "completed" => Ok(Self::Completed),
            "incomplete" => Ok(Self::Incomplete),
            "not attempted" | "not_attempted" => Ok(Self::NotAttempted),
            "unknown" => Ok(Self::Unknown),
            other => Err(LmsStandardError::InvalidCompletionStatus(other.to_owned())),
        }
    }
}

/// Normalized SCORM 2004 `cmi.success_status` value.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Scorm2004SuccessStatus {
    Passed,
    Failed,
    #[default]
    Unknown,
}

impl Scorm2004SuccessStatus {
    /// Parses a SCORM 2004 success status token.
    pub fn parse(raw: &str) -> Result<Self, LmsStandardError> {
        match raw.trim() {
            "passed" => Ok(Self::Passed),
            "failed" => Ok(Self::Failed),
            "unknown" => Ok(Self::Unknown),
            other => Err(LmsStandardError::InvalidSuccessStatus(other.to_owned())),
        }
    }
}

/// Raw SCORM 2004 (`API_1484_11`) CMI payload submitted by a runtime player.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Scorm2004Cmi {
    pub completion_status: Option<String>,
    pub success_status: Option<String>,
    pub score_scaled: Option<f64>,
    pub score_raw: Option<f64>,
    pub score_min: Option<f64>,
    pub score_max: Option<f64>,
    pub progress_measure: Option<f64>,
    pub session_time: Option<String>,
    pub total_time: Option<String>,
    pub location: Option<String>,
    pub suspend_data: Option<String>,
    pub exit: Option<String>,
}

/// Validated and normalized SCORM 2004 progress snapshot.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NormalizedScormProgress {
    pub completion_status: Scorm2004CompletionStatus,
    pub success_status: Scorm2004SuccessStatus,
    pub score_scaled: Option<f64>,
    pub score_raw: Option<f64>,
    pub score_min: Option<f64>,
    pub score_max: Option<f64>,
    pub progress_measure: Option<f64>,
    pub session_time_cs: u64,
    pub total_time_cs: u64,
    pub location: Option<String>,
    pub suspend_data: Option<String>,
    pub exit: Option<String>,
}

/// Parses a non-negative ISO-8601 duration into centiseconds using checked integer math.
///
/// Supports `P[nY][nM][nD][T[nH][nM][n[.frac]S]]` and week-only `PnW`.
/// Uses SCORM 2004 year (365.25 days) and month (365.25/12 days) factors, and
/// truncates fractional seconds beyond centiseconds while verifying all digits.
pub fn parse_iso8601_duration_cs(raw: &str) -> Result<u64, LmsStandardError> {
    let body = raw
        .strip_prefix('P')
        .ok_or(LmsStandardError::InvalidDuration)?;
    if body.is_empty() {
        return Err(LmsStandardError::InvalidDuration);
    }

    let (date_part, time_part) = match body.split_once('T') {
        Some((date, time)) => {
            if time.is_empty() || time.contains('T') {
                return Err(LmsStandardError::InvalidDuration);
            }
            (date, Some(time))
        }
        None => (body, None),
    };

    let mut total_cs: u64 = 0;
    let mut saw_component = false;

    if !date_part.is_empty() {
        total_cs = parse_date_duration_cs(date_part, time_part.is_some())?;
        saw_component = true;
    }

    if let Some(time) = time_part {
        let time_cs = parse_time_duration_cs(time)?;
        total_cs = total_cs
            .checked_add(time_cs)
            .ok_or(LmsStandardError::DurationOverflow)?;
        saw_component = true;
    }

    if !saw_component {
        return Err(LmsStandardError::InvalidDuration);
    }

    Ok(total_cs)
}

/// Formats centiseconds as a canonical ISO-8601 duration string (`PT...S`).
pub fn format_iso8601_duration_cs(cs: u64) -> String {
    if cs == 0 {
        return "PT0S".to_owned();
    }

    let hours = cs / CS_PER_HOUR;
    let rem = cs % CS_PER_HOUR;
    let minutes = rem / CS_PER_MINUTE;
    let rem = rem % CS_PER_MINUTE;
    let seconds = rem / CS_PER_SECOND;
    let centis = rem % CS_PER_SECOND;

    let mut out = String::from("PT");
    if hours > 0 {
        out.push_str(&hours.to_string());
        out.push('H');
    }
    if minutes > 0 {
        out.push_str(&minutes.to_string());
        out.push('M');
    }
    if centis > 0 {
        out.push_str(&seconds.to_string());
        out.push('.');
        if centis.is_multiple_of(10) {
            out.push_str(&(centis / 10).to_string());
        } else {
            if centis < 10 {
                out.push('0');
            }
            out.push_str(&centis.to_string());
        }
        out.push('S');
    } else if seconds > 0 {
        out.push_str(&seconds.to_string());
        out.push('S');
    }
    out
}

/// Validates and normalizes a SCORM 2004 CMI snapshot.
pub fn normalize_scorm_2004_cmi(
    input: &Scorm2004Cmi,
) -> Result<NormalizedScormProgress, LmsStandardError> {
    let completion_status = match input.completion_status.as_deref() {
        Some(raw) => Scorm2004CompletionStatus::parse(raw)?,
        None => Scorm2004CompletionStatus::Unknown,
    };
    let success_status = match input.success_status.as_deref() {
        Some(raw) => Scorm2004SuccessStatus::parse(raw)?,
        None => Scorm2004SuccessStatus::Unknown,
    };

    let score_scaled = match input.score_scaled {
        Some(value) => Some(validate_unit_float(
            value,
            -1.0,
            1.0,
            LmsStandardError::ScoreOutOfRange("score_scaled"),
        )?),
        None => None,
    };
    let score_raw = match input.score_raw {
        Some(value) => Some(validate_finite_float(
            value,
            LmsStandardError::ScoreOutOfRange("score_raw"),
        )?),
        None => None,
    };
    let score_min = match input.score_min {
        Some(value) => Some(validate_finite_float(
            value,
            LmsStandardError::ScoreOutOfRange("score_min"),
        )?),
        None => None,
    };
    let score_max = match input.score_max {
        Some(value) => Some(validate_finite_float(
            value,
            LmsStandardError::ScoreOutOfRange("score_max"),
        )?),
        None => None,
    };
    if let (Some(min), Some(max)) = (score_min, score_max)
        && min > max
    {
        return Err(LmsStandardError::InvalidScoreBounds);
    }

    let progress_measure = match input.progress_measure {
        Some(value) => Some(validate_unit_float(
            value,
            0.0,
            1.0,
            LmsStandardError::ProgressMeasureOutOfRange,
        )?),
        None => None,
    };

    let session_time_cs = match input.session_time.as_deref() {
        Some(raw) => parse_iso8601_duration_cs(raw)?,
        None => 0,
    };
    let total_time_cs = match input.total_time.as_deref() {
        Some(raw) => parse_iso8601_duration_cs(raw)?,
        None => 0,
    };

    if let Some(location) = input.location.as_deref()
        && location.chars().count() > SCORM_MAX_LOCATION_CHARS
    {
        return Err(LmsStandardError::LocationTooLong);
    }
    if let Some(suspend_data) = input.suspend_data.as_deref()
        && suspend_data.len() > SCORM_MAX_SUSPEND_DATA_BYTES
    {
        return Err(LmsStandardError::SuspendDataTooLong);
    }

    Ok(NormalizedScormProgress {
        completion_status,
        success_status,
        score_scaled,
        score_raw,
        score_min,
        score_max,
        progress_measure,
        session_time_cs,
        total_time_cs,
        location: input.location.clone(),
        suspend_data: input.suspend_data.clone(),
        exit: input.exit.clone(),
    })
}

/// cmi5 Assignable Unit `moveOn` satisfaction criteria.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Cmi5MoveOn {
    Passed,
    Completed,
    CompletedAndPassed,
    CompletedOrPassed,
    NotApplicable,
}

/// Official cmi5 / ADL xAPI verbs used in session lifecycle and outcome evaluation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Cmi5Verb {
    Launched,
    Initialized,
    Completed,
    Passed,
    Failed,
    Abandoned,
    Waived,
    Terminated,
    Satisfied,
}

impl Cmi5Verb {
    /// Returns the official ADL / cmi5 verb IRI.
    pub fn iri(&self) -> &'static str {
        match self {
            Self::Launched => "http://adlnet.gov/expapi/verbs/launched",
            Self::Initialized => "http://adlnet.gov/expapi/verbs/initialized",
            Self::Completed => "http://adlnet.gov/expapi/verbs/completed",
            Self::Passed => "http://adlnet.gov/expapi/verbs/passed",
            Self::Failed => "http://adlnet.gov/expapi/verbs/failed",
            Self::Abandoned => "https://w3id.org/xapi/adl/verbs/abandoned",
            Self::Waived => "https://w3id.org/xapi/adl/verbs/waived",
            Self::Terminated => "http://adlnet.gov/expapi/verbs/terminated",
            Self::Satisfied => "https://w3id.org/xapi/adl/verbs/satisfied",
        }
    }

    /// Resolves a verb from its exact official ADL / cmi5 IRI.
    pub fn from_iri(iri: &str) -> Option<Self> {
        match iri {
            "http://adlnet.gov/expapi/verbs/launched" => Some(Self::Launched),
            "http://adlnet.gov/expapi/verbs/initialized" => Some(Self::Initialized),
            "http://adlnet.gov/expapi/verbs/completed" => Some(Self::Completed),
            "http://adlnet.gov/expapi/verbs/passed" => Some(Self::Passed),
            "http://adlnet.gov/expapi/verbs/failed" => Some(Self::Failed),
            "https://w3id.org/xapi/adl/verbs/abandoned" => Some(Self::Abandoned),
            "https://w3id.org/xapi/adl/verbs/waived" => Some(Self::Waived),
            "http://adlnet.gov/expapi/verbs/terminated" => Some(Self::Terminated),
            "https://w3id.org/xapi/adl/verbs/satisfied" => Some(Self::Satisfied),
            _ => None,
        }
    }
}

/// Configuration for building a cmi5 AU launch URL.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Cmi5LaunchConfig {
    pub endpoint: String,
    pub fetch_url: String,
    pub actor_json: String,
    pub registration: String,
    pub activity_id: String,
    pub move_on: Cmi5MoveOn,
    pub mastery_score: Option<f64>,
}

/// Validates a cmi5 launch configuration and appends percent-encoded cmi5 launch
/// query parameters (`endpoint`, `fetch`, `actor`, `registration`, `activityId`).
pub fn build_cmi5_launch_url(
    base_launch_url: &str,
    cfg: &Cmi5LaunchConfig,
) -> Result<String, LmsStandardError> {
    validate_cmi5_url(base_launch_url, "base_launch_url")?;
    validate_cmi5_url(&cfg.endpoint, "endpoint")?;
    validate_cmi5_url(&cfg.fetch_url, "fetch_url")?;

    require_non_empty(&cfg.actor_json, "actor_json")?;
    let actor_value: Value =
        serde_json::from_str(&cfg.actor_json).map_err(|_| LmsStandardError::InvalidActorJson)?;
    if !actor_value.is_object() {
        return Err(LmsStandardError::InvalidActorJson);
    }

    require_non_empty(&cfg.registration, "registration")?;
    if !is_uuid_any_case(&cfg.registration) {
        return Err(LmsStandardError::InvalidUuid("registration"));
    }

    require_non_empty(&cfg.activity_id, "activity_id")?;

    if let Some(mastery_score) = cfg.mastery_score {
        validate_unit_float(
            mastery_score,
            0.0,
            1.0,
            LmsStandardError::MasteryScoreOutOfRange,
        )?;
    }

    let (base_without_fragment, fragment) = match base_launch_url.split_once('#') {
        Some((before, frag)) => (before, Some(frag)),
        None => (base_launch_url, None),
    };
    let separator = if base_without_fragment.contains('?') {
        if base_without_fragment.ends_with('?') || base_without_fragment.ends_with('&') {
            ""
        } else {
            "&"
        }
    } else {
        "?"
    };

    let mut out = String::from(base_without_fragment);
    out.push_str(separator);
    out.push_str("endpoint=");
    out.push_str(&percent_encode_query_value(&cfg.endpoint));
    out.push_str("&fetch=");
    out.push_str(&percent_encode_query_value(&cfg.fetch_url));
    out.push_str("&actor=");
    out.push_str(&percent_encode_query_value(&cfg.actor_json));
    out.push_str("&registration=");
    out.push_str(&percent_encode_query_value(&cfg.registration));
    out.push_str("&activityId=");
    out.push_str(&percent_encode_query_value(&cfg.activity_id));

    if let Some(frag) = fragment {
        out.push('#');
        out.push_str(frag);
    }
    Ok(out)
}

/// Flattened cmi5 statement fields used for domain validation and `moveOn` checks.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Cmi5Statement {
    pub id: Option<String>,
    pub actor_id: String,
    pub verb_iri: String,
    pub activity_id: String,
    pub registration: String,
    pub score_scaled: Option<f64>,
    pub success: Option<bool>,
    pub completion: Option<bool>,
    pub duration: Option<String>,
    pub timestamp: Option<String>,
}

/// Outcome of validating a cmi5 statement against AU `moveOn` and mastery rules.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Cmi5Evaluation {
    pub verb: Cmi5Verb,
    pub duration_cs: Option<u64>,
    pub completed: bool,
    pub passed: bool,
    pub move_on_satisfied: bool,
}

/// Validates a cmi5 statement and evaluates whether the AU `moveOn` rule is satisfied.
pub fn validate_cmi5_statement(
    stmt: &Cmi5Statement,
    move_on: Cmi5MoveOn,
    mastery_score: Option<f64>,
) -> Result<Cmi5Evaluation, LmsStandardError> {
    if let Some(id) = stmt.id.as_deref() {
        require_non_empty(id, "id")?;
    }
    require_non_empty(&stmt.actor_id, "actor_id")?;
    require_non_empty(&stmt.activity_id, "activity_id")?;
    require_non_empty(&stmt.registration, "registration")?;
    if !is_uuid_any_case(&stmt.registration) {
        return Err(LmsStandardError::InvalidUuid("registration"));
    }
    if let Some(timestamp) = stmt.timestamp.as_deref() {
        require_non_empty(timestamp, "timestamp")?;
    }

    let verb = Cmi5Verb::from_iri(&stmt.verb_iri)
        .ok_or_else(|| LmsStandardError::UnknownCmi5Verb(stmt.verb_iri.clone()))?;

    let score_scaled = match stmt.score_scaled {
        Some(score) => Some(validate_unit_float(
            score,
            -1.0,
            1.0,
            LmsStandardError::ScoreOutOfRange("score_scaled"),
        )?),
        None => None,
    };
    let mastery_score = match mastery_score {
        Some(score) => Some(validate_unit_float(
            score,
            0.0,
            1.0,
            LmsStandardError::MasteryScoreOutOfRange,
        )?),
        None => None,
    };

    let duration_cs = match stmt.duration.as_deref() {
        Some(raw) => Some(parse_iso8601_duration_cs(raw)?),
        None => None,
    };

    let completed = match stmt.completion {
        Some(flag) => flag,
        None => matches!(verb, Cmi5Verb::Completed),
    };

    let passed = match (verb, stmt.success, score_scaled, mastery_score) {
        (Cmi5Verb::Failed, _, _, _) | (_, Some(false), _, _) => false,
        (Cmi5Verb::Passed, None, score, Some(mastery)) | (_, Some(true), score, Some(mastery)) => {
            score.is_none_or(|value| value >= mastery)
        }
        (Cmi5Verb::Passed, None, _, None) | (_, Some(true), _, None) => true,
        (_, None, Some(score), Some(mastery)) => score >= mastery,
        (_, None, _, _) => false,
    };

    let move_on_satisfied = if matches!(verb, Cmi5Verb::Waived | Cmi5Verb::Satisfied) {
        true
    } else {
        match move_on {
            Cmi5MoveOn::Passed => passed,
            Cmi5MoveOn::Completed => completed,
            Cmi5MoveOn::CompletedAndPassed => completed && passed,
            Cmi5MoveOn::CompletedOrPassed => completed || passed,
            Cmi5MoveOn::NotApplicable => true,
        }
    };

    Ok(Cmi5Evaluation {
        verb,
        duration_cs,
        completed,
        passed,
        move_on_satisfied,
    })
}

/// Raw video lesson progress telemetry reported by a learner client.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LessonProgressInput {
    pub course_run_id: String,
    pub lesson_id: String,
    pub position_secs: u64,
    pub duration_secs: u64,
    pub completed: bool,
    pub playback_rate_hundredths: u16,
}

/// Normalized video lesson progress state with automatic completion threshold evaluation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LessonProgressSummary {
    pub course_run_id: String,
    pub lesson_id: String,
    pub position_secs: u64,
    pub duration_secs: u64,
    pub watched_percent: u8,
    pub auto_completed: bool,
    pub playback_rate_hundredths: u16,
}

/// Validates and evaluates video `lesson_progress` telemetry.
pub fn evaluate_lesson_progress(
    input: &LessonProgressInput,
) -> Result<LessonProgressSummary, LmsStandardError> {
    require_non_empty(&input.course_run_id, "course_run_id")?;
    if !is_uuid_any_case(&input.course_run_id) {
        return Err(LmsStandardError::InvalidUuid("course_run_id"));
    }
    require_non_empty(&input.lesson_id, "lesson_id")?;

    if !(MIN_PLAYBACK_RATE_HUNDREDTHS..=MAX_PLAYBACK_RATE_HUNDREDTHS)
        .contains(&input.playback_rate_hundredths)
    {
        return Err(LmsStandardError::InvalidPlaybackRate(
            input.playback_rate_hundredths,
        ));
    }

    let position_secs = if input.duration_secs > 0 {
        input.position_secs.min(input.duration_secs)
    } else {
        input.position_secs
    };

    let watched_percent = if input.duration_secs == 0 {
        if input.completed { 100 } else { 0 }
    } else {
        let pct = (u128::from(position_secs) * 100) / u128::from(input.duration_secs);
        u8::try_from(pct.min(100)).unwrap_or(100)
    };

    let auto_completed = input.completed || watched_percent >= AUTO_COMPLETE_WATCH_PERCENT;

    Ok(LessonProgressSummary {
        course_run_id: input.course_run_id.clone(),
        lesson_id: input.lesson_id.clone(),
        position_secs,
        duration_secs: input.duration_secs,
        watched_percent,
        auto_completed,
        playback_rate_hundredths: input.playback_rate_hundredths,
    })
}

/// Drip-release rule controlling when a module or lesson unlocks for a learner.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct DripScheduleRule {
    pub unlock_at: Option<String>,
    pub offset_days: Option<u16>,
}

/// Evaluated drip-unlock status for a learner on a given calendar date.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DripAvailability {
    pub unlocked: bool,
    pub unlock_on: Option<String>,
    pub days_remaining: i64,
}

/// Evaluates whether content governed by `rule` is unlocked on `today` for a
/// learner enrolled on `enrolment_date`. All dates use strict `YYYY-MM-DD` form.
pub fn evaluate_drip_unlock(
    enrolment_date: &str,
    rule: &DripScheduleRule,
    today: &str,
) -> Result<DripAvailability, LmsStandardError> {
    let enrolment =
        parse_iso_date(enrolment_date).ok_or(LmsStandardError::InvalidDate("enrolment_date"))?;
    let today_date = parse_iso_date(today).ok_or(LmsStandardError::InvalidDate("today"))?;

    let fixed_unlock = match rule.unlock_at.as_deref() {
        Some(raw) => Some(parse_iso_date(raw).ok_or(LmsStandardError::InvalidDate("unlock_at"))?),
        None => None,
    };
    let offset_unlock = match rule.offset_days {
        Some(days) => {
            let span = Span::new()
                .try_days(i64::from(days))
                .map_err(|_| LmsStandardError::DateOverflow)?;
            Some(
                enrolment
                    .checked_add(span)
                    .map_err(|_| LmsStandardError::DateOverflow)?,
            )
        }
        None => None,
    };

    let unlock_date = match (fixed_unlock, offset_unlock) {
        (Some(fixed), Some(offset)) => Some(fixed.max(offset)),
        (Some(fixed), None) => Some(fixed),
        (None, Some(offset)) => Some(offset),
        (None, None) => None,
    };

    let Some(target) = unlock_date else {
        return Ok(DripAvailability {
            unlocked: true,
            unlock_on: None,
            days_remaining: 0,
        });
    };

    let diff_days = i64::from(
        today_date
            .until(target)
            .map_err(|_| LmsStandardError::DateOverflow)?
            .get_days(),
    );
    let unlocked = diff_days <= 0;
    let days_remaining = if unlocked { 0 } else { diff_days };

    Ok(DripAvailability {
        unlocked,
        unlock_on: Some(format_iso_date(target)),
        days_remaining,
    })
}

fn parse_date_duration_cs(date_part: &str, has_time: bool) -> Result<u64, LmsStandardError> {
    let mut rest = date_part;
    let mut total_cs: u64 = 0;
    let mut last_rank: u8 = 0;
    let mut saw_week = false;

    while !rest.is_empty() {
        let (value, after_digits) = take_u64_digits(rest)?;
        let mut chars = after_digits.chars();
        let unit = chars.next().ok_or(LmsStandardError::InvalidDuration)?;
        rest = chars.as_str();

        let (rank, factor) = match unit {
            'W' => {
                // ISO 8601 week form `PnW` cannot mix with Y/M/D or time parts.
                if last_rank != 0 || !rest.is_empty() || has_time {
                    return Err(LmsStandardError::InvalidDuration);
                }
                saw_week = true;
                (4, CS_PER_WEEK)
            }
            'Y' => (1, CS_PER_YEAR),
            'M' => (2, CS_PER_MONTH),
            'D' => (3, CS_PER_DAY),
            _ => return Err(LmsStandardError::InvalidDuration),
        };
        if !saw_week && rank <= last_rank {
            return Err(LmsStandardError::InvalidDuration);
        }
        last_rank = rank;

        let part_cs = value
            .checked_mul(factor)
            .ok_or(LmsStandardError::DurationOverflow)?;
        total_cs = total_cs
            .checked_add(part_cs)
            .ok_or(LmsStandardError::DurationOverflow)?;
    }

    Ok(total_cs)
}

fn parse_time_duration_cs(time_part: &str) -> Result<u64, LmsStandardError> {
    let mut rest = time_part;
    let mut total_cs: u64 = 0;
    let mut last_rank: u8 = 0;

    while !rest.is_empty() {
        let (value, after_digits) = take_u64_digits(rest)?;
        let (frac_cs, after_number) = if let Some(after_dot) = after_digits.strip_prefix('.') {
            let (centis, tail) = take_fraction_centiseconds(after_dot)?;
            if !tail.starts_with('S') {
                return Err(LmsStandardError::InvalidDuration);
            }
            (centis, tail)
        } else {
            (0, after_digits)
        };

        let mut chars = after_number.chars();
        let unit = chars.next().ok_or(LmsStandardError::InvalidDuration)?;
        rest = chars.as_str();

        let (rank, factor) = match unit {
            'H' => (1, CS_PER_HOUR),
            'M' => (2, CS_PER_MINUTE),
            'S' => (3, CS_PER_SECOND),
            _ => return Err(LmsStandardError::InvalidDuration),
        };
        if rank <= last_rank {
            return Err(LmsStandardError::InvalidDuration);
        }
        last_rank = rank;

        let part_cs = value
            .checked_mul(factor)
            .and_then(|v| v.checked_add(frac_cs))
            .ok_or(LmsStandardError::DurationOverflow)?;
        total_cs = total_cs
            .checked_add(part_cs)
            .ok_or(LmsStandardError::DurationOverflow)?;
    }

    Ok(total_cs)
}

fn take_u64_digits(input: &str) -> Result<(u64, &str), LmsStandardError> {
    let digit_len = input.bytes().take_while(u8::is_ascii_digit).count();
    if digit_len == 0 {
        return Err(LmsStandardError::InvalidDuration);
    }
    let value = input[..digit_len]
        .parse::<u64>()
        .map_err(|_| LmsStandardError::DurationOverflow)?;
    Ok((value, &input[digit_len..]))
}

fn take_fraction_centiseconds(input: &str) -> Result<(u64, &str), LmsStandardError> {
    let digit_len = input.bytes().take_while(u8::is_ascii_digit).count();
    if digit_len == 0 {
        return Err(LmsStandardError::InvalidDuration);
    }
    let digits = &input.as_bytes()[..digit_len];
    let tenths = u64::from(digits[0] - b'0');
    let hundredths = if digit_len >= 2 {
        u64::from(digits[1] - b'0')
    } else {
        0
    };
    Ok((tenths * 10 + hundredths, &input[digit_len..]))
}

fn validate_finite_float(value: f64, err: LmsStandardError) -> Result<f64, LmsStandardError> {
    if !value.is_finite() {
        return Err(err);
    }
    Ok(if value == 0.0 { 0.0 } else { value })
}

fn validate_unit_float(
    value: f64,
    min: f64,
    max: f64,
    err: LmsStandardError,
) -> Result<f64, LmsStandardError> {
    let finite = validate_finite_float(value, err.clone())?;
    if !(min..=max).contains(&finite) {
        return Err(err);
    }
    Ok(finite)
}

fn require_non_empty(raw: &str, field: &'static str) -> Result<(), LmsStandardError> {
    if raw.trim().is_empty() {
        return Err(LmsStandardError::EmptyField(field));
    }
    Ok(())
}

fn validate_cmi5_url(raw: &str, field: &'static str) -> Result<(), LmsStandardError> {
    if raw.is_empty() {
        return Err(LmsStandardError::EmptyField(field));
    }
    if raw
        .bytes()
        .any(|b| b.is_ascii_whitespace() || b.is_ascii_control())
    {
        return Err(LmsStandardError::InvalidUrl(field));
    }

    let rest = if let Some(after) = strip_ascii_prefix_ignore_case(raw, "https://") {
        after
    } else if let Some(after) = strip_ascii_prefix_ignore_case(raw, "http://") {
        if !is_localhost_authority(after) {
            return Err(LmsStandardError::InvalidUrl(field));
        }
        after
    } else {
        return Err(LmsStandardError::InvalidUrl(field));
    };

    let authority_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let authority = &rest[..authority_end];
    if authority.is_empty() || authority.contains('@') {
        return Err(LmsStandardError::InvalidUrl(field));
    }

    let (host, port) = if let Some(after_bracket) = authority.strip_prefix('[') {
        let Some((ipv6, tail)) = after_bracket.split_once(']') else {
            return Err(LmsStandardError::InvalidUrl(field));
        };
        if ipv6.is_empty() {
            return Err(LmsStandardError::InvalidUrl(field));
        }
        if tail.is_empty() {
            (ipv6, None)
        } else if let Some(p) = tail.strip_prefix(':') {
            (ipv6, Some(p))
        } else {
            return Err(LmsStandardError::InvalidUrl(field));
        }
    } else if let Some((h, p)) = authority.split_once(':') {
        (h, Some(p))
    } else {
        (authority, None)
    };

    if host.is_empty() {
        return Err(LmsStandardError::InvalidUrl(field));
    }
    if let Some(p) = port
        && (p.is_empty() || !p.bytes().all(|b| b.is_ascii_digit()) || p.parse::<u16>().is_err())
    {
        return Err(LmsStandardError::InvalidUrl(field));
    }
    Ok(())
}

fn strip_ascii_prefix_ignore_case<'a>(input: &'a str, prefix: &str) -> Option<&'a str> {
    let input_bytes = input.as_bytes();
    let prefix_bytes = prefix.as_bytes();
    if input_bytes.len() < prefix_bytes.len() {
        return None;
    }
    input_bytes[..prefix_bytes.len()]
        .eq_ignore_ascii_case(prefix_bytes)
        .then(|| &input[prefix_bytes.len()..])
}

fn is_localhost_authority(after_scheme: &str) -> bool {
    let authority_end = after_scheme
        .find(['/', '?', '#'])
        .unwrap_or(after_scheme.len());
    let authority = &after_scheme[..authority_end];
    let host = if authority.starts_with('[') {
        authority
            .find(']')
            .map(|idx| &authority[..=idx])
            .unwrap_or("")
    } else {
        authority.split(':').next().unwrap_or("")
    };
    host.eq_ignore_ascii_case("localhost") || host == "127.0.0.1" || host == "[::1]"
}

fn percent_encode_query_value(raw: &str) -> String {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut out = String::with_capacity(raw.len());
    for byte in raw.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~') {
            out.push(char::from(byte));
        } else {
            out.push('%');
            out.push(char::from(HEX[usize::from(byte >> 4)]));
            out.push(char::from(HEX[usize::from(byte & 0x0f)]));
        }
    }
    out
}

fn parse_iso_date(raw: &str) -> Option<Date> {
    let bytes = raw.as_bytes();
    if bytes.len() != 10 || bytes[4] != b'-' || bytes[7] != b'-' {
        return None;
    }
    if !bytes[0..4].iter().all(u8::is_ascii_digit)
        || !bytes[5..7].iter().all(u8::is_ascii_digit)
        || !bytes[8..10].iter().all(u8::is_ascii_digit)
    {
        return None;
    }
    let year = raw[0..4].parse::<i16>().ok()?;
    let month = raw[5..7].parse::<i8>().ok()?;
    let day = raw[8..10].parse::<i8>().ok()?;
    if year < 1 {
        return None;
    }
    Date::new(year, month, day).ok()
}

fn format_iso_date(date: Date) -> String {
    format!("{:04}-{:02}-{:02}", date.year(), date.month(), date.day())
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE_UUID: &str = "12345678-9abc-def0-1234-56789abcdef0";
    const SECOND_UUID: &str = "abcdef01-2345-6789-abcd-ef0123456789";

    #[test]
    fn iso8601_duration_parses_and_round_trips_canonical_forms() {
        assert_eq!(parse_iso8601_duration_cs("PT0S"), Ok(0));
        assert_eq!(parse_iso8601_duration_cs("PT0.00S"), Ok(0));
        assert_eq!(parse_iso8601_duration_cs("PT1H2M3.45S"), Ok(372_345));
        assert_eq!(parse_iso8601_duration_cs("PT1H2M3.5S"), Ok(372_350));
        assert_eq!(parse_iso8601_duration_cs("PT1H2M3.05S"), Ok(372_305));
        assert_eq!(parse_iso8601_duration_cs("PT1.239S"), Ok(123));
        assert_eq!(parse_iso8601_duration_cs("P1DT2H"), Ok(9_360_000));
        assert_eq!(parse_iso8601_duration_cs("P2W"), Ok(120_960_000));
        assert_eq!(
            parse_iso8601_duration_cs("P1Y2M3DT4H5M6.78S"),
            Ok(CS_PER_YEAR
                + 2 * CS_PER_MONTH
                + 3 * CS_PER_DAY
                + 4 * CS_PER_HOUR
                + 5 * CS_PER_MINUTE
                + 678)
        );

        assert_eq!(format_iso8601_duration_cs(0), "PT0S");
        assert_eq!(format_iso8601_duration_cs(372_345), "PT1H2M3.45S");
        assert_eq!(format_iso8601_duration_cs(372_350), "PT1H2M3.5S");
        assert_eq!(format_iso8601_duration_cs(372_305), "PT1H2M3.05S");
        assert_eq!(format_iso8601_duration_cs(360_000), "PT1H");
        assert_eq!(format_iso8601_duration_cs(6_000), "PT1M");
        assert_eq!(format_iso8601_duration_cs(500), "PT5S");

        for cs in [0_u64, 1, 10, 99, 100, 372_345, 9_360_000, u64::MAX] {
            let formatted = format_iso8601_duration_cs(cs);
            assert_eq!(parse_iso8601_duration_cs(&formatted), Ok(cs));
        }
    }

    #[test]
    fn iso8601_duration_rejects_negative_empty_malformed_and_overflow() {
        for invalid in [
            "", "P", "PT", "P1DT", "-PT1S", "+PT1S", "PT-1S", "PT+1S", "PT1.S", "PT.5S",
            "PT1.2.3S", "PT1.23aS", "P2W1D", "P2WT1H", "P1H", "PT1D", "PT1S2M", "PT1H1H", "PT1S ",
            " PT1S", "pt1s", "PT1TT2S", "PT5", "PT1.5M",
        ] {
            assert_eq!(
                parse_iso8601_duration_cs(invalid),
                Err(LmsStandardError::InvalidDuration),
                "expected InvalidDuration for {invalid:?}"
            );
        }

        assert_eq!(
            parse_iso8601_duration_cs("PT9999999999999999999999S"),
            Err(LmsStandardError::DurationOverflow)
        );
        assert_eq!(
            parse_iso8601_duration_cs("P99999999999999D"),
            Err(LmsStandardError::DurationOverflow)
        );
        assert_eq!(
            parse_iso8601_duration_cs("PT184467440737095517S"),
            Err(LmsStandardError::DurationOverflow)
        );
    }

    #[test]
    fn scorm_2004_normalizes_valid_payload_and_defaults() {
        let defaults = normalize_scorm_2004_cmi(&Scorm2004Cmi::default());
        assert_eq!(
            defaults,
            Ok(NormalizedScormProgress {
                completion_status: Scorm2004CompletionStatus::Unknown,
                success_status: Scorm2004SuccessStatus::Unknown,
                score_scaled: None,
                score_raw: None,
                score_min: None,
                score_max: None,
                progress_measure: None,
                session_time_cs: 0,
                total_time_cs: 0,
                location: None,
                suspend_data: None,
                exit: None,
            })
        );

        let full = Scorm2004Cmi {
            completion_status: Some("not attempted".to_owned()),
            success_status: Some("passed".to_owned()),
            score_scaled: Some(-0.0),
            score_raw: Some(85.5),
            score_min: Some(0.0),
            score_max: Some(100.0),
            progress_measure: Some(0.75),
            session_time: Some("PT12M34.56S".to_owned()),
            total_time: Some("P1DT1H".to_owned()),
            location: Some("slide-42".to_owned()),
            suspend_data: Some("a".repeat(SCORM_MAX_SUSPEND_DATA_BYTES)),
            exit: Some("suspend".to_owned()),
        };
        let normalized = normalize_scorm_2004_cmi(&full);
        assert_eq!(
            normalized,
            Ok(NormalizedScormProgress {
                completion_status: Scorm2004CompletionStatus::NotAttempted,
                success_status: Scorm2004SuccessStatus::Passed,
                score_scaled: Some(0.0),
                score_raw: Some(85.5),
                score_min: Some(0.0),
                score_max: Some(100.0),
                progress_measure: Some(0.75),
                session_time_cs: 75_456,
                total_time_cs: 9_000_000,
                location: Some("slide-42".to_owned()),
                suspend_data: Some("a".repeat(SCORM_MAX_SUSPEND_DATA_BYTES)),
                exit: Some("suspend".to_owned()),
            })
        );

        assert_eq!(
            Scorm2004CompletionStatus::parse("not_attempted"),
            Ok(Scorm2004CompletionStatus::NotAttempted)
        );
        assert_eq!(
            Scorm2004CompletionStatus::parse("completed"),
            Ok(Scorm2004CompletionStatus::Completed)
        );
        assert_eq!(
            Scorm2004CompletionStatus::parse("incomplete"),
            Ok(Scorm2004CompletionStatus::Incomplete)
        );
        assert_eq!(
            Scorm2004SuccessStatus::parse("failed"),
            Ok(Scorm2004SuccessStatus::Failed)
        );
    }

    #[test]
    fn scorm_2004_rejects_invalid_status_scores_and_limits() {
        assert_eq!(
            normalize_scorm_2004_cmi(&Scorm2004Cmi {
                completion_status: Some("done".to_owned()),
                ..Scorm2004Cmi::default()
            }),
            Err(LmsStandardError::InvalidCompletionStatus("done".to_owned()))
        );
        assert_eq!(
            normalize_scorm_2004_cmi(&Scorm2004Cmi {
                success_status: Some("pass".to_owned()),
                ..Scorm2004Cmi::default()
            }),
            Err(LmsStandardError::InvalidSuccessStatus("pass".to_owned()))
        );
        for bad_scaled in [-1.01, 1.01, f64::NAN, f64::INFINITY] {
            assert_eq!(
                normalize_scorm_2004_cmi(&Scorm2004Cmi {
                    score_scaled: Some(bad_scaled),
                    ..Scorm2004Cmi::default()
                }),
                Err(LmsStandardError::ScoreOutOfRange("score_scaled"))
            );
        }
        assert_eq!(
            normalize_scorm_2004_cmi(&Scorm2004Cmi {
                score_min: Some(80.0),
                score_max: Some(70.0),
                ..Scorm2004Cmi::default()
            }),
            Err(LmsStandardError::InvalidScoreBounds)
        );
        assert_eq!(
            normalize_scorm_2004_cmi(&Scorm2004Cmi {
                progress_measure: Some(1.1),
                ..Scorm2004Cmi::default()
            }),
            Err(LmsStandardError::ProgressMeasureOutOfRange)
        );
        assert_eq!(
            normalize_scorm_2004_cmi(&Scorm2004Cmi {
                location: Some("é".repeat(SCORM_MAX_LOCATION_CHARS + 1)),
                ..Scorm2004Cmi::default()
            }),
            Err(LmsStandardError::LocationTooLong)
        );
        assert_eq!(
            normalize_scorm_2004_cmi(&Scorm2004Cmi {
                suspend_data: Some("x".repeat(SCORM_MAX_SUSPEND_DATA_BYTES + 1)),
                ..Scorm2004Cmi::default()
            }),
            Err(LmsStandardError::SuspendDataTooLong)
        );
        assert!(
            normalize_scorm_2004_cmi(&Scorm2004Cmi {
                location: Some("é".repeat(SCORM_MAX_LOCATION_CHARS)),
                ..Scorm2004Cmi::default()
            })
            .is_ok()
        );
    }

    #[test]
    fn cmi5_verb_iris_round_trip() {
        let all = [
            Cmi5Verb::Launched,
            Cmi5Verb::Initialized,
            Cmi5Verb::Completed,
            Cmi5Verb::Passed,
            Cmi5Verb::Failed,
            Cmi5Verb::Abandoned,
            Cmi5Verb::Waived,
            Cmi5Verb::Terminated,
            Cmi5Verb::Satisfied,
        ];
        for verb in all {
            assert_eq!(Cmi5Verb::from_iri(verb.iri()), Some(verb));
        }
        assert_eq!(Cmi5Verb::from_iri("https://example.com/unknown"), None);
    }

    #[test]
    fn cmi5_launch_url_validates_and_encodes_parameters() {
        let cfg = Cmi5LaunchConfig {
            endpoint: "https://lrs.luminovia.example/xapi/".to_owned(),
            fetch_url: "https://portal.luminovia.example/cmi5/fetch?token=a+b&mode=1".to_owned(),
            actor_json: r#"{"objectType":"Agent","mbox":"mailto:learner@example.com"}"#.to_owned(),
            registration: SAMPLE_UUID.to_owned(),
            activity_id: "https://luminovia.example/au/1?v=2".to_owned(),
            move_on: Cmi5MoveOn::CompletedAndPassed,
            mastery_score: Some(0.8),
        };
        let url = build_cmi5_launch_url("https://cdn.luminovia.example/au/index.html#start", &cfg);
        let Ok(url) = url else {
            panic!("expected valid launch URL, got {url:?}");
        };
        assert!(url.starts_with("https://cdn.luminovia.example/au/index.html?endpoint="));
        assert!(url.ends_with("#start"));
        assert!(url.contains(
            "fetch=https%3A%2F%2Fportal.luminovia.example%2Fcmi5%2Ffetch%3Ftoken%3Da%2Bb%26mode%3D1"
        ));
        assert!(url.contains("activityId=https%3A%2F%2Fluminovia.example%2Fau%2F1%3Fv%3D2"));

        let existing_query = build_cmi5_launch_url("https://cdn.example/au?mode=review", &cfg);
        let Ok(existing_query) = existing_query else {
            panic!("expected valid launch URL with existing query, got {existing_query:?}");
        };
        assert!(existing_query.starts_with("https://cdn.example/au?mode=review&endpoint="));

        // Localhost HTTP allowed for local development across host spellings.
        for local_url in [
            "http://localhost:3000/au",
            "http://127.0.0.1:8080/au",
            "http://[::1]:8080/au",
        ] {
            assert!(build_cmi5_launch_url(local_url, &cfg).is_ok());
        }

        // Non-localhost HTTP, lookalike hosts, userinfo, and invalid params rejected.
        for bad_base in [
            "http://example.com/au",
            "http://localhost.evil.com/au",
            "http://user:pass@localhost:3000/au",
            "https://[::1]evil/au",
            "https://example.com:99999/au",
            "ftp://example.com/au",
            "https://example.com/au bad",
        ] {
            assert_eq!(
                build_cmi5_launch_url(bad_base, &cfg),
                Err(LmsStandardError::InvalidUrl("base_launch_url"))
            );
        }

        let mut bad_reg = cfg.clone();
        bad_reg.registration = "not-a-uuid".to_owned();
        assert_eq!(
            build_cmi5_launch_url("https://cdn.example/au", &bad_reg),
            Err(LmsStandardError::InvalidUuid("registration"))
        );

        let mut bad_actor = cfg.clone();
        bad_actor.actor_json = "[]".to_owned();
        assert_eq!(
            build_cmi5_launch_url("https://cdn.example/au", &bad_actor),
            Err(LmsStandardError::InvalidActorJson)
        );

        let mut bad_mastery = cfg;
        bad_mastery.mastery_score = Some(1.5);
        assert_eq!(
            build_cmi5_launch_url("https://cdn.example/au", &bad_mastery),
            Err(LmsStandardError::MasteryScoreOutOfRange)
        );
    }

    #[test]
    fn cmi5_statement_validation_evaluates_all_move_on_modes() {
        let base_stmt = Cmi5Statement {
            id: Some(SECOND_UUID.to_owned()),
            actor_id: "mailto:learner@example.com".to_owned(),
            verb_iri: Cmi5Verb::Passed.iri().to_owned(),
            activity_id: "https://luminovia.example/au/1".to_owned(),
            registration: SAMPLE_UUID.to_owned(),
            score_scaled: Some(0.85),
            success: Some(true),
            completion: Some(false),
            duration: Some("PT10M5S".to_owned()),
            timestamp: Some("2026-12-26T00:00:00Z".to_owned()),
        };

        assert_eq!(
            validate_cmi5_statement(&base_stmt, Cmi5MoveOn::Passed, Some(0.8)),
            Ok(Cmi5Evaluation {
                verb: Cmi5Verb::Passed,
                duration_cs: Some(60_500),
                completed: false,
                passed: true,
                move_on_satisfied: true,
            })
        );
        assert_eq!(
            validate_cmi5_statement(&base_stmt, Cmi5MoveOn::Passed, Some(0.9)).map(|e| e.passed),
            Ok(false)
        );
        assert_eq!(
            validate_cmi5_statement(&base_stmt, Cmi5MoveOn::CompletedAndPassed, Some(0.8))
                .map(|e| e.move_on_satisfied),
            Ok(false)
        );
        assert_eq!(
            validate_cmi5_statement(&base_stmt, Cmi5MoveOn::CompletedOrPassed, Some(0.8))
                .map(|e| e.move_on_satisfied),
            Ok(true)
        );
        assert_eq!(
            validate_cmi5_statement(&base_stmt, Cmi5MoveOn::NotApplicable, Some(0.99))
                .map(|e| e.move_on_satisfied),
            Ok(true)
        );

        let completed_stmt = Cmi5Statement {
            verb_iri: Cmi5Verb::Completed.iri().to_owned(),
            completion: None,
            success: None,
            score_scaled: None,
            ..base_stmt.clone()
        };
        assert_eq!(
            validate_cmi5_statement(&completed_stmt, Cmi5MoveOn::Completed, None),
            Ok(Cmi5Evaluation {
                verb: Cmi5Verb::Completed,
                duration_cs: Some(60_500),
                completed: true,
                passed: false,
                move_on_satisfied: true,
            })
        );

        let waived_stmt = Cmi5Statement {
            verb_iri: Cmi5Verb::Waived.iri().to_owned(),
            completion: Some(false),
            success: Some(false),
            ..base_stmt.clone()
        };
        assert_eq!(
            validate_cmi5_statement(&waived_stmt, Cmi5MoveOn::CompletedAndPassed, Some(0.8))
                .map(|e| e.move_on_satisfied),
            Ok(true)
        );

        let failed_stmt = Cmi5Statement {
            verb_iri: Cmi5Verb::Failed.iri().to_owned(),
            success: Some(true),
            score_scaled: Some(0.95),
            ..base_stmt.clone()
        };
        assert_eq!(
            validate_cmi5_statement(&failed_stmt, Cmi5MoveOn::Passed, Some(0.8)).map(|e| e.passed),
            Ok(false)
        );

        let unknown_verb = Cmi5Statement {
            verb_iri: "https://example.com/custom".to_owned(),
            ..base_stmt
        };
        assert_eq!(
            validate_cmi5_statement(&unknown_verb, Cmi5MoveOn::Completed, None),
            Err(LmsStandardError::UnknownCmi5Verb(
                "https://example.com/custom".to_owned()
            ))
        );
    }

    #[test]
    fn lesson_progress_clamps_computes_percent_and_auto_completes() {
        let near = evaluate_lesson_progress(&LessonProgressInput {
            course_run_id: SAMPLE_UUID.to_owned(),
            lesson_id: "lesson-1".to_owned(),
            position_secs: 899,
            duration_secs: 1000,
            completed: false,
            playback_rate_hundredths: 100,
        });
        assert_eq!(
            near,
            Ok(LessonProgressSummary {
                course_run_id: SAMPLE_UUID.to_owned(),
                lesson_id: "lesson-1".to_owned(),
                position_secs: 899,
                duration_secs: 1000,
                watched_percent: 89,
                auto_completed: false,
                playback_rate_hundredths: 100,
            })
        );

        let clamped = evaluate_lesson_progress(&LessonProgressInput {
            course_run_id: SAMPLE_UUID.to_owned(),
            lesson_id: SECOND_UUID.to_owned(),
            position_secs: 1200,
            duration_secs: 1000,
            completed: false,
            playback_rate_hundredths: 400,
        });
        assert_eq!(
            clamped,
            Ok(LessonProgressSummary {
                course_run_id: SAMPLE_UUID.to_owned(),
                lesson_id: SECOND_UUID.to_owned(),
                position_secs: 1000,
                duration_secs: 1000,
                watched_percent: 100,
                auto_completed: true,
                playback_rate_hundredths: 400,
            })
        );

        assert_eq!(
            evaluate_lesson_progress(&LessonProgressInput {
                course_run_id: SAMPLE_UUID.to_owned(),
                lesson_id: "l1".to_owned(),
                position_secs: 90,
                duration_secs: 100,
                completed: false,
                playback_rate_hundredths: 25,
            })
            .map(|s| (s.watched_percent, s.auto_completed)),
            Ok((90, true))
        );

        assert_eq!(
            evaluate_lesson_progress(&LessonProgressInput {
                course_run_id: SAMPLE_UUID.to_owned(),
                lesson_id: "l1".to_owned(),
                position_secs: 50,
                duration_secs: 0,
                completed: true,
                playback_rate_hundredths: 150,
            })
            .map(|s| (s.position_secs, s.watched_percent, s.auto_completed)),
            Ok((50, 100, true))
        );

        assert_eq!(
            evaluate_lesson_progress(&LessonProgressInput {
                course_run_id: "bad-id".to_owned(),
                lesson_id: "l1".to_owned(),
                position_secs: 10,
                duration_secs: 100,
                completed: false,
                playback_rate_hundredths: 100,
            }),
            Err(LmsStandardError::InvalidUuid("course_run_id"))
        );
        assert_eq!(
            evaluate_lesson_progress(&LessonProgressInput {
                course_run_id: SAMPLE_UUID.to_owned(),
                lesson_id: "   ".to_owned(),
                position_secs: 10,
                duration_secs: 100,
                completed: false,
                playback_rate_hundredths: 100,
            }),
            Err(LmsStandardError::EmptyField("lesson_id"))
        );
        for bad_rate in [0_u16, 24, 401] {
            assert_eq!(
                evaluate_lesson_progress(&LessonProgressInput {
                    course_run_id: SAMPLE_UUID.to_owned(),
                    lesson_id: "l1".to_owned(),
                    position_secs: 10,
                    duration_secs: 100,
                    completed: false,
                    playback_rate_hundredths: bad_rate,
                }),
                Err(LmsStandardError::InvalidPlaybackRate(bad_rate))
            );
        }
    }

    #[test]
    fn drip_unlock_handles_none_offset_fixed_later_date_and_leap_years() {
        assert_eq!(
            evaluate_drip_unlock("2026-01-01", &DripScheduleRule::default(), "2026-01-01"),
            Ok(DripAvailability {
                unlocked: true,
                unlock_on: None,
                days_remaining: 0,
            })
        );

        assert_eq!(
            evaluate_drip_unlock(
                "2026-01-01",
                &DripScheduleRule {
                    unlock_at: None,
                    offset_days: Some(7),
                },
                "2026-01-05"
            ),
            Ok(DripAvailability {
                unlocked: false,
                unlock_on: Some("2026-01-08".to_owned()),
                days_remaining: 3,
            })
        );

        assert_eq!(
            evaluate_drip_unlock(
                "2026-01-01",
                &DripScheduleRule {
                    unlock_at: Some("2026-01-20".to_owned()),
                    offset_days: Some(7),
                },
                "2026-01-10"
            ),
            Ok(DripAvailability {
                unlocked: false,
                unlock_on: Some("2026-01-20".to_owned()),
                days_remaining: 10,
            })
        );

        assert_eq!(
            evaluate_drip_unlock(
                "2026-01-01",
                &DripScheduleRule {
                    unlock_at: Some("2026-01-05".to_owned()),
                    offset_days: Some(7),
                },
                "2026-01-08"
            ),
            Ok(DripAvailability {
                unlocked: true,
                unlock_on: Some("2026-01-08".to_owned()),
                days_remaining: 0,
            })
        );

        assert_eq!(
            evaluate_drip_unlock(
                "2024-02-28",
                &DripScheduleRule {
                    unlock_at: None,
                    offset_days: Some(1),
                },
                "2024-02-28"
            ),
            Ok(DripAvailability {
                unlocked: false,
                unlock_on: Some("2024-02-29".to_owned()),
                days_remaining: 1,
            })
        );

        assert_eq!(
            evaluate_drip_unlock("2026-02-30", &DripScheduleRule::default(), "2026-01-01"),
            Err(LmsStandardError::InvalidDate("enrolment_date"))
        );
        assert_eq!(
            evaluate_drip_unlock(
                "9999-12-30",
                &DripScheduleRule {
                    unlock_at: None,
                    offset_days: Some(5),
                },
                "2026-01-01"
            ),
            Err(LmsStandardError::DateOverflow)
        );
    }
}
