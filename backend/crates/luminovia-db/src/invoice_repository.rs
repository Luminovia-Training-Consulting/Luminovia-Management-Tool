//! Optional SQLx adapter with an isolated command pool. The caller authenticates the user first.
//! No API request parameter may supply the actor or the connection settings.
#[macro_use]
mod context_dao;
mod insert_dao;
mod mutation_dao;
pub(crate) mod pricing;
mod projection_dao;
pub use projection_dao::{placement_facts_signature, workspace_scoring_signature};
mod row_dao;
pub use pricing::{PRICING_ROUTES, PricingRequest, commission_quote_signatures};
mod academy_activity_dao;
pub use academy_activity_dao::{AcademyWrite, academy_write_hooks};
pub(crate) mod academy;
pub use academy::academy_manage_delegation_hooks;
pub use academy::{
    academy_assignment_signatures, academy_enrolment_signature, academy_removal_signature,
    academy_role_hooks,
};
pub mod builder;
#[cfg(test)]
mod fixture_dao;
#[cfg(test)]
use fixture_dao as dao_fixture;
pub(crate) mod journal_dao;
pub mod scoped_worker_dao;
pub mod worker_receipts_dao;

/// Stable ordered DAO signatures for the reader and maintenance installers.
pub fn audit_signatures() -> impl Iterator<Item = (&'static str, &'static str)> {
    journal_dao::producer_signatures().chain(journal_dao::signatures())
}
pub use academy::seat_revision::advance_installation_seat_revision;
pub use academy::seats::installation_occupancy;
mod academy_capacity;
pub(crate) mod academy_profile;
pub use academy_profile::{academy_customer_settings_hooks, support_grant_signatures};
mod academy_upload;
mod access;
mod access_files;
pub(crate) mod accounting;
mod activity_dao;
pub use accounting::activity_dao::{accounting_hooks, invoice_review_statement};
mod api_routes {
    // Path, parameter type, transaction mode and handler are kept together.
    macro_rules! api_routes{
    (@fresh $input:ident) => {false};
    (@fresh $input:ident, $predicate:path) => {$predicate($input)};
    (@exec $execute:ident, $request:ident) => {
        impl InvoiceRepository{
            pub async fn $execute(&self,session:InvoiceSession,req:$request)->Result<Vec<u8>>{
                let (path,write,fresh)=req.route_meta();
                let mut tx=self.request_transaction(&session,false,path,write,fresh).await?;
                let data=req.invoke(&mut tx).await?;
                tx.commit().await?;
                serde_json::to_vec(&data).map_err(|_|INVALID)
            }
        }
    };
    ($paths:ident,$request:ident,custom; $($name:ident($input:ty),$route:literal,$write:literal,$handler:path $(, $fresh:path)?);+ $(;)?)=>{
        super::api_routes::api_routes!(@body $paths,$request; $($name($input),$route,$write,$handler $(, $fresh)?);+);
    };
    ($paths:ident,$request:ident,$execute:ident; $($name:ident($input:ty),$route:literal,$write:literal,$handler:path $(, $fresh:path)?);+ $(;)?)=>{
        super::api_routes::api_routes!(@body $paths,$request; $($name($input),$route,$write,$handler $(, $fresh)?);+);
        super::api_routes::api_routes!(@exec $execute, $request);
    };
    (@body $paths:ident,$request:ident; $($name:ident($input:ty),$route:literal,$write:literal,$handler:path $(, $fresh:path)?);+ $(;)?)=>{
        pub const $paths:&[&str]=&[$(concat!("/rest/v1/rpc/",$route)),+];
        enum Endpoint{$($name($input)),+}
        pub struct $request(Endpoint);
        impl $request{
            // The release verifier uses the very same write flag as the transaction.
            pub(crate) fn requires_write(path:&str)->bool {
                match path {
                    $(concat!("/rest/v1/rpc/",$route)=>$write,)+
                    _=>unreachable!("unregistered handler"),
                }
            }
            fn route_meta(&self)->(&'static str,bool,bool){
                match &self.0{
                    $(Endpoint::$name(_input)=>(concat!("/rpc/",$route),$write,
                        super::api_routes::api_routes!(@fresh _input $(, $fresh)?)),)+
                }
            }
            pub fn parse(path:&str,body:&[u8])->Option<Self>{
                let body=if body.is_empty(){b"{}".as_slice()}else{body};
                Some(Self(match path.strip_prefix("/rest/v1/rpc/")?{
                    $($route=>Endpoint::$name(arguments(body)?),)+
                    _=>return None,
                }))
            }
            pub(super) async fn invoke(self,db:&mut sqlx::PgConnection)->Result<serde_json::Value>{
                match self.0{$(Endpoint::$name(input)=>$handler(db,input).await,)+}
            }
        }
        impl super::nested::FromCommand for $request {
            fn from_command(path:&str,args:serde_json::Value)->Option<Self>{
                Some(Self(match path.strip_prefix("/rest/v1/rpc/")?{
                    $($route=>Endpoint::$name(super::nested::decode(args)?),)+
                    _=>return None,
                }))
            }
        }
    }
}
    pub(super) use api_routes;
}
pub(crate) mod archives;
pub(crate) mod assessments;
mod assignment_snapshot;
pub use assignment_snapshot::assignment_snapshot_signatures;
pub(crate) mod assistance;
pub use assistance::{
    announcement_activity_hooks, announcement_archive_activity_hooks, support_activity_hooks,
};
mod attempt_history;
pub(crate) mod attendance;
mod audience {
    //! Evaluate once per publication snapshot, including batch candidate searches.
    //! Priority opens to everyone at the cutoff. Selected-only offers close then.
    use super::{ReadError, period::stamp};
    use jiff::Timestamp;

    #[derive(Clone, Copy, Default)]
    pub(super) enum Audience {
        #[default]
        Open,
        Closed,
        Invited {
            expires: Option<Timestamp>,
        },
    }

    impl Audience {
        pub(super) fn at(
            state: Option<&str>,
            mode: Option<&str>,
            until: Option<&str>,
            now: Timestamp,
        ) -> Result<Self, ReadError> {
            if !matches!(state, Some("active" | "expired"))
                || !matches!(mode, Some("selected" | "priority"))
            {
                return Ok(Self::Open);
            }
            let selected = mode == Some("selected");
            let end = match until {
                Some("infinity") => return Ok(Self::Invited { expires: None }),
                None | Some("-infinity") => None,
                Some(raw) => Some(stamp(raw)?),
            };
            Ok(match end {
                Some(t) if t > now => Self::Invited {
                    expires: selected.then_some(t),
                },
                _ if selected => Self::Closed,
                _ => Self::Open,
            })
        }

        pub(super) fn allows(self, invited: bool) -> bool {
            match self {
                Self::Open => true,
                Self::Closed => false,
                Self::Invited { .. } => invited,
            }
        }
        // A selected-only admission must still be valid at the protected write.
        pub(super) fn expires(self) -> Option<Timestamp> {
            match self {
                Self::Invited { expires } => expires,
                _ => None,
            }
        }
    }
}
mod authoring;
mod billing_upload;
pub(crate) mod branding;
pub mod business_activity;
pub use business_activity::activity_fingerprint;
mod course_edit_dao;
pub use course_edit_dao::CourseWrite;
mod capabilities;
mod chat;
mod chat_effects;
pub(crate) mod chat_history;
pub(crate) mod chat_write;
mod claim_rules;
pub use claim_rules::{job_lock_statement, windows_statement};
pub(crate) mod claims;
pub use claims::commerce_signature;
pub(crate) mod comments;
mod course_hooks;
mod course_state_dao;
pub use course_state_dao::course_state_statements;
mod course_ownership;
pub(crate) mod course_series;
pub use course_series::{copy_template_hooks, course_slot_hooks};
pub(crate) mod coursework;
pub use coursework::{submission_intake_hooks, withdraw_submission_signature};
mod deletion_index;
pub(crate) mod deletion_review;
pub(crate) mod discussions;
mod enrolment_pins;
pub(crate) mod enrolments;
pub use enrolments::registration_statements;
mod exam_papers;
mod exam_write_dao;
pub use exam_write_dao::{exam_requirement_signature, exam_write_hooks, timed_setting_signature};
mod support_changes_dao;
pub use support_changes_dao::support_change_hooks;
pub(crate) mod exams;
pub use exams::settings_activity_hooks;
pub(crate) mod files_admin;
pub(crate) mod forum;
pub use forum::{
    answer_signature, forum_cleanup_signature, forum_creation_hooks, forum_edit_hooks,
    metadata_activity_hooks, moderation_signature,
};
pub(crate) mod grading;
pub(crate) mod handover;
pub(crate) mod import_orders;
pub use import_orders::import_offer_statement;
pub use learning_files::{material_restore_statement, material_statements};
pub use package_upload::upload_submission_statement;
pub use submission::{invoice_create_statement, invoice_item_statement};
pub mod integration_worker;
pub(crate) mod integrations;
mod invoice_item {
    //! Authority for a live lecturer invoice line. Submissions bind the locked,
    //! lecturer-owned claim/approval. Reviews read only the same invoice's
    //! matching, unrevoked approval under the finance role. Neither path accepts
    //! approval terms, prices or an interim flag supplied by a caller.
    use super::ReadError;

    type Result<T> = std::result::Result<T, ReadError>;
    const STALE: ReadError = ReadError::Conflict;
    const BAD: ReadError = ReadError::BadRequest;

    pub(super) enum Authority {
        Ordinary {
            confirmed: bool,
            reserved: bool,
        },
        Exception {
            amount: i128,
            currency: String,
            due: String,
            reserved: bool,
        },
        Series {
            kind: String,
            gross: i128,
            credited: i128,
            currency: String,
            due: String,
        },
    }

    pub(super) enum Activation {
        Insert,
        // The review command writes only 'active'. It always validates the
        // immutable kind read from the original row under the invoice lock.
        Review { was_active: bool },
    }

    impl Authority {
        pub(super) fn validate(
            &self,
            action: Activation,
            interim: bool,
            amount: i128,
            currency: &str,
            due: &str,
        ) -> Result<()> {
            if !matches!(self, Self::Series { .. }) && interim {
                return Err(BAD);
            }
            let (approved, expected_currency, expected_due) = match self {
                Self::Ordinary { reserved: true, .. } | Self::Exception { reserved: true, .. } => {
                    return Err(STALE);
                }
                Self::Ordinary { confirmed, .. } => {
                    return if *confirmed { Ok(()) } else { Err(BAD) };
                }
                Self::Exception {
                    amount,
                    currency,
                    due,
                    ..
                } => (*amount, currency, due),
                Self::Series {
                    kind,
                    gross,
                    credited,
                    currency,
                    due,
                } => {
                    if matches!(action, Activation::Review { was_active: false })
                        || (kind == "interim") != interim
                        || !matches!(kind.as_str(), "interim" | "final")
                        || credited > gross
                    {
                        return Err(STALE);
                    }
                    (
                        gross.checked_sub(*credited).ok_or(ReadError::Invalid)?,
                        currency,
                        due,
                    )
                }
            };
            if amount != approved
                || currency != expected_currency.as_str()
                || due != expected_due.as_str()
            {
                return Err(STALE);
            }
            Ok(())
        }
    }

    /// Bind only the invoice validated by this transaction. The installer
    /// additionally restricts the writer role, isolation and exact statements.
    pub(super) async fn authorise(db: &mut sqlx::PgConnection, invoice: &str) -> Result<()> {
        local_context!(db, "authorised_invoice" => invoice).await?;
        Ok(())
    }
}
mod job_effects;
mod json_budget;
mod launches;
pub(crate) mod learning_files;
mod learning_notices;
mod learning_remaining;
mod learning_scan;
pub(crate) mod lti;
pub mod mail_worker;
pub(crate) mod materials;
pub(crate) mod messaging;
mod nested;
pub mod notice_policy;
mod notification_create;
mod offer_mail;
pub(crate) mod organisations;
pub use oversight::auth_clear_signature;
pub mod oversight;
mod package_upload;
pub(crate) mod packages;
pub(crate) mod participants;
pub use attendance::mark_signature;
pub use participants::participant_membership_hooks;
pub use webhook_worker::webhook_finish_signature;
mod scoped_activity_dao;
pub use scoped_activity_dao::{ScopedWrite, scoped_activity_hooks};
pub(crate) mod pathways;
pub use pathways::{path_program_create_hooks, path_step_signature};
pub(crate) mod people;
pub(crate) mod plan;
pub use plan::{RecordedWrite, plan_activity_hooks, plan_activity_signatures, recorded_hooks};
pub(crate) mod planner_blocks;
pub use planner_blocks::{
    block_edit_template_hooks, block_load_template_hooks, block_load_times_hooks,
};
mod png {
    use flate2::{Crc, Decompress, FlushDecompress, Status};

    const SIGNATURE: &[u8; 8] = b"\x89PNG\r\n\x1a\n";
    const MAX_EDGE: u32 = 512;

    /// Validate canonical small RGB/RGBA PNG bytes and return their dimensions.
    /// Decompression is capped at the exact scanline size plus one byte.
    pub(super) fn validate(bytes: &[u8], max_exclusive: usize) -> Option<(u32, u32)> {
        if bytes.len() < 57 || bytes.len() >= max_exclusive || bytes.get(..8)? != SIGNATURE {
            return None;
        }
        let mut at = 8usize;
        let (mut width, mut height, mut channels) = (0u32, 0u32, 0usize);
        let (mut seen_data, mut data_ended, mut ended) = (false, false, false);
        let mut compressed = std::borrow::Cow::Borrowed(&bytes[..0]);
        while at < bytes.len() {
            let header_end = at.checked_add(8)?;
            let length_bytes: [u8; 4] = bytes.get(at..at.checked_add(4)?)?.try_into().ok()?;
            let length = usize::try_from(u32::from_be_bytes(length_bytes)).ok()?;
            let payload_end = header_end.checked_add(length)?;
            let chunk_end = payload_end.checked_add(4)?;
            let chunk_type = bytes.get(at.checked_add(4)?..header_end)?;
            let chunk = bytes.get(header_end..payload_end)?;
            let crc_bytes: [u8; 4] = bytes.get(payload_end..chunk_end)?.try_into().ok()?;
            let mut crc = Crc::new();
            crc.update(chunk_type);
            crc.update(chunk);
            if crc.sum() != u32::from_be_bytes(crc_bytes) {
                return None;
            }
            if chunk_type == b"IHDR" {
                if at != 8 || length != 13 || width != 0 {
                    return None;
                }
                width = u32::from_be_bytes(chunk.get(..4)?.try_into().ok()?);
                height = u32::from_be_bytes(chunk.get(4..8)?.try_into().ok()?);
                channels = match chunk[9] {
                    6 => 4,
                    2 => 3,
                    _ => 0,
                };
                if width == 0
                    || height == 0
                    || width > MAX_EDGE
                    || height > MAX_EDGE
                    || chunk[8] != 8
                    || channels == 0
                    || chunk[10] != 0
                    || chunk[11] != 0
                    || chunk[12] != 0
                {
                    return None;
                }
            } else if width == 0 {
                return None;
            } else if chunk_type == b"IDAT" {
                if data_ended {
                    return None;
                }
                seen_data = true;
                // The usual single-IDAT image needs no compressed-data copy.
                if compressed.is_empty() {
                    compressed = std::borrow::Cow::Borrowed(chunk);
                } else if !chunk.is_empty() {
                    let data = compressed.to_mut();
                    data.try_reserve(chunk.len()).ok()?;
                    data.extend_from_slice(chunk);
                }
            } else if chunk_type == b"IEND" {
                if !seen_data || length != 0 || chunk_end != bytes.len() {
                    return None;
                }
                ended = true;
            } else {
                if seen_data {
                    data_ended = true;
                }
                let allowed = (chunk_type == b"sRGB" && length == 1 && chunk[0] <= 3)
                    || (chunk_type == b"pHYs" && length == 9 && chunk[8] <= 1);
                if !allowed {
                    return None;
                }
            }
            at = chunk_end;
        }
        if !ended {
            return None;
        }
        let row = 1usize.checked_add(usize::try_from(width).ok()?.checked_mul(channels)?)?;
        let expected = row.checked_mul(usize::try_from(height).ok()?)?;
        // A read returning EOF alone does not establish that the zlib trailer
        // was present. Require StreamEnd and consumption of the entire payload.
        let mut decoder = Decompress::new(true);
        let mut pixels = vec![0; expected.checked_add(1)?];
        let status = decoder
            .decompress(&compressed, &mut pixels, FlushDecompress::Finish)
            .ok()?;
        if status != Status::StreamEnd
            || decoder.total_in() != compressed.len() as u64
            || decoder.total_out() != expected as u64
            || pixels[..expected].chunks_exact(row).any(|line| line[0] > 4)
        {
            return None;
        }
        Some((width, height))
    }
}
mod platform_compliance_dao;
pub use platform_compliance_dao::{
    AuthSessionEntry, AuthSessionRevokeOutcome, AuthSessionsOutcome, ComplianceDaoError,
    DEFAULT_DLQ_LIST_LIMIT, MAX_DLQ_LIST_LIMIT, MAX_DLQ_REPLAY_IDS, WebhookDlqEntry,
    WebhookDlqReplayOutcome,
};
pub(crate) mod portal;
pub(crate) mod profiles;
pub use profiles::account_hooks;
mod capacity_dao;
pub(crate) mod progress;
mod publication;
mod pwa;
pub(crate) mod readiness;
mod single_capacity;
pub use capacity_dao::CapacityWrite;
pub mod slot_write;
mod staffing;
mod submission_policy {
    //! Shared by learner eligibility and the isolated files worker.
    use jiff::Timestamp;

    /// A team date replaces the default. A personal extension can only lengthen it.
    pub(super) fn assignment_due(
        base: Timestamp,
        team: Option<Timestamp>,
        extension: Option<Timestamp>,
    ) -> Timestamp {
        let due = team.unwrap_or(base);
        extension.map_or(due, |at| due.max(at))
    }

    pub(super) fn may_attempt(previous: Option<i32>, review: Option<&str>, limit: i32) -> bool {
        match previous {
            None => limit > 0,
            Some(n) => n < limit && review == Some("revision_requested"),
        }
    }
}
pub use readiness::{course_start_ready, readiness_business_hooks, readiness_state_statements};
mod registry;
pub mod routes;
mod schedule_webhooks;
mod storage_usage;
pub mod webhook_worker;
pub use learning_scan::worker as learning_worker;
pub(crate) mod edge_users;
pub mod entry_worker;
pub mod file_worker;
pub mod identity_worker;
pub mod launch_worker;
pub use deletion_review::{DeletionReviewRequest, deletion_audit_statements, removal};
pub(crate) mod mail_settings;
pub use billing_upload::worker as billing_worker;
pub use mail_settings::mail_state_statements;
pub use pwa::{BrandUpload, PwaRequest};
mod invitations_admin;
pub use invitations_admin::invitation_state_statements;
mod reservations;
pub use reservations::{reservation_hooks, reservation_signatures};
mod role_admission;
mod role_authority {
    //! Shared platform ordering only. Each command still decides which permissions
    //! are required and whether equal-ranked peers can be managed.
    pub(super) const ROLES: [&str; 7] = [
        "admin",
        "client",
        "guest",
        "lecturer",
        "management",
        "participant",
        "senior_lecturer",
    ];

    pub(super) fn rank(role: &str) -> u8 {
        match role {
            "admin" => 3,
            "management" => 2,
            r if ROLES.contains(&r) => 1,
            _ => 0,
        }
    }
}
pub(crate) mod search;
pub(crate) mod staff_accounts;
pub use staff_accounts::account_membership_hooks;
pub(crate) mod staff_api;
pub use staff_api::clock_hooks;
pub(crate) mod submission;
mod swap_dao;
pub(crate) mod targets;
pub use taxonomy::{ImportTopics, prior as taxonomy_prior, taxonomy_lock_signatures};
mod taxonomy;
mod text_case;
mod token_meter {
    //! Fixed-window charging shared by account tokens and company keys.
    //! The caller owns the row lock and samples time after acquiring it.
    //! A backwards clock adjustment must never grant a second request budget.
    use super::{
        ReadError,
        period::{stamp, utc},
    };
    use jiff::Timestamp;
    use sqlx::{Row, postgres::PgRow};

    pub(super) fn charge(row: &PgRow, now: Timestamp) -> Result<Option<(String, i32)>, ReadError> {
        let start = row
            .try_get::<Option<&str>, _>("window_started_at")?
            .map(stamp)
            .transpose()?;
        let Some(start) = start.filter(|t| now.as_microsecond() - t.as_microsecond() < 60_000_000)
        else {
            return Ok(Some((utc(now), 1)));
        };
        match row.try_get::<i32, _>("window_requests")? {
            ..0 => Err(ReadError::Invalid),
            60.. => Ok(None),
            count => Ok(Some((utc(start), count + 1))),
        }
    }
}
pub(crate) mod topics;
pub(crate) mod wiki;
pub use wiki::wiki_activity_hooks;
pub(crate) mod workflow;
pub use swap_dao::swap_hooks;
mod workflow_activity_dao;
pub use workflow_activity_dao::{closeout_statements, policy_pin_statements, workflow_hooks};
pub(crate) mod workspace;
pub use accounting::{ACCOUNTING_ROUTES, AccountingRequest};
pub use catalogue::enquiry_hooks;
pub use catalogue::{TaxonomyWrite, catalogue_topic_hooks, taxonomy_writes};
pub use catalogue::{import_receipt_signatures, role_signature};
pub use registry::PortalRequest;
pub use workspace::{
    attendance_signatures, certificate_activity_hooks, created_ws_edit_settings_hooks,
    updated_ws_edit_settings_hooks, workspace_share_signature, workspace_state_statements,
};
pub(crate) mod catalogue;
pub use catalogue::catalogue_hooks;
pub use catalogue::request_publication_signature;
pub use catalogue::{
    CATALOGUE_ROUTES, CatalogueRequest, class_activity_hooks, company_activity_hooks,
    creator_copy_hooks,
};
pub use catalogue::{
    cancellation_hooks, cancellation_signature, premium_create_hooks, premium_settings_hooks,
    profile_activity_hooks, submission_hooks,
};
mod amendments;
pub(crate) mod jobs;
mod orders;
mod publication_material;
pub mod scheduled;
mod subject;
pub use amendments::revision_statements;
pub use jobs::{JOB_ROUTES, JobRequest, JobWrite, job_write_hooks};
pub use jobs::{JobCommand, JobRevision, job_command_hooks, job_revision_hooks};
pub use jobs::{job_change_hooks, replanned_course_signatures};
pub use jobs::{job_decision_hooks, job_decision_signatures};
mod canonical;
mod consent_effects;
mod contracts;
pub(crate) mod editor;
pub use editor::{edit_template_activity_hooks, exam_activity_hooks};
mod intake_dao;
pub use intake_dao::{IntakeWrite, intake_hooks};
pub(crate) mod exchange;
pub use exchange::{
    filled_job_activity_hooks, filled_job_statement, import_template_activity_hooks,
};
pub(crate) mod framework;
pub(crate) mod preferences;
pub use preferences::{CalendarCommand, calendar_hooks, invitation_edit_activity_hooks};
mod receipts;
mod reminder_sources;
pub use editor::{EDITOR_ROUTES, EditError};
pub use exchange::intake::{Failure as ImportFailure, IMPORT_ROUTES};
pub use exchange::{BATCH, EXCHANGE_ROUTES, ExchangeRequest};
pub use framework::{FRAMEWORK_ROUTES, FrameworkRequest};
pub use preferences::{PERSONAL_ROUTES, PersonalRequest};
pub(crate) mod analytics;
pub(crate) mod work;
pub use work::{WORK_ROUTES, WorkRequest};
mod links {
    //! Shared meeting URL validation for delivery and calendar entries.
    pub(super) fn secure_url(s: &str) -> bool {
        let Some(rest) = s.strip_prefix("https://") else {
            return false;
        };
        if s.chars().count() > 2000
            || s.chars()
                .any(|c| c.is_control() || c.is_whitespace() || matches!(c, '<' | '>' | '"' | '\\'))
        {
            return false;
        }
        let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
        let host = if let Some((host, port)) = authority.split_once(':') {
            if port.len() > 5
                || !port.bytes().all(|b| b.is_ascii_digit())
                || !port.parse::<u16>().is_ok_and(|p| p > 0)
            {
                return false;
            }
            host
        } else {
            authority
        };
        host.as_bytes()
            .first()
            .is_some_and(u8::is_ascii_alphanumeric)
            && host
                .as_bytes()
                .last()
                .is_some_and(u8::is_ascii_alphanumeric)
            && host
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'.' | b'-'))
    }

    pub(super) fn reachable(name: &str, email: &str, phone: &str) -> bool {
        if name.trim_matches(' ').is_empty() {
            return false;
        }
        if !email.contains('\\')
            && !email.chars().any(char::is_whitespace)
            && let Some((local, domain)) = email.split_once('@')
            && !local.is_empty()
            && !domain.contains('@')
            && domain.len() > 2
            && domain.as_bytes()[1..domain.len() - 1].contains(&b'.')
        {
            return true;
        }
        if !(3..=50).contains(&phone.len()) {
            return false;
        }
        let digits: String = phone.chars().filter(|c| !" ()./-".contains(*c)).collect();
        let number = digits.strip_prefix('+').unwrap_or(&digits);
        (3..=20).contains(&number.len()) && number.bytes().all(|c| c.is_ascii_digit())
    }
}
pub(crate) mod training;
pub use training::{DeliveryRequest, PreparationRequest, TrainingRequest};
pub(crate) mod settlement;
pub use settlement::{AssignmentExport, ReconcileRequest, SettlementRequest};
pub(crate) mod control;
pub use control::ControlRequest;
pub(crate) mod learning;
pub use learning::LearningRequest;
mod period;
mod write_limits;
pub use analytics::AnalyticsRequest;
pub(crate) mod commission;
mod forecast;
mod revenue;
pub(crate) mod staff;
mod summary;
mod vacancies;
pub use commission::CommissionRequest;
pub use staff::StaffRequest;
pub(crate) mod earnings;
pub use earnings::EarningsRequest;
mod ordered_rows;
pub(crate) mod records;
pub use records::{PaymentRequest, RecordRequest};

pub use luminovia_domain::{Assurance, InvoiceSession};
use luminovia_domain::{
    identifiers::parse_uuid_bytes,
    invoice_ledger::Payment,
    invoice_overview::invoice_cents,
    invoice_snapshot::{decode_invoice, encode},
};
use sqlx::{
    PgPool,
    postgres::{PgConnectOptions, PgPoolOptions},
};
use std::time::Duration;

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum ReadError {
    AcademySeatLimit,
    AcademyCourseUnpublished,
    AcademyCourseCapacityReached,
    InvoiceReviewRequired,
    InvoiceNotReady,
    InvoiceNumberConflict,
    ActiveInvoice,
    PasswordSetup,
    AuthenticatorRequired,
    ExistingCourse,
    RateLimited,
    FinancialReview,
    BadRequest,
    Conflict,
    Denied,
    Unavailable,
    TooLarge,
    Invalid,
}
impl From<sqlx::Error> for ReadError {
    fn from(error: sqlx::Error) -> Self {
        match error.as_database_error().and_then(|e| e.code()).as_deref() {
            Some("42501") => Self::Denied,
            Some("40001" | "40P01" | "23505" | "23503" | "23P01" | "PT409") => Self::Conflict,
            Some("22023" | "22P02" | "23502" | "23514") => Self::BadRequest,
            _ => Self::Unavailable,
        }
    }
}
const SERIALIZABLE_RETRY_ATTEMPTS: usize = 3;

pub(super) fn should_retry_conflict(error: ReadError, attempt: usize) -> bool {
    error == ReadError::Conflict && attempt + 1 < SERIALIZABLE_RETRY_ATTEMPTS
}

#[cfg(test)]
#[test]
fn serializable_retry_policy_retries_only_conflicts_for_up_to_three_attempts() {
    assert!(should_retry_conflict(ReadError::Conflict, 0));
    assert!(should_retry_conflict(ReadError::Conflict, 1));
    assert!(!should_retry_conflict(ReadError::Conflict, 2));
    assert!(!should_retry_conflict(ReadError::BadRequest, 0));
    assert!(!should_retry_conflict(ReadError::ExistingCourse, 0));
}

#[cfg(test)]
#[test]
fn sqlstate_mapping_covers_integrity_and_conflict_codes() {
    use sqlx::error::{DatabaseError, ErrorKind};
    use std::borrow::Cow;
    use std::fmt;

    #[derive(Debug)]
    struct StubDbError(&'static str);

    impl fmt::Display for StubDbError {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            f.write_str(self.0)
        }
    }

    impl std::error::Error for StubDbError {}

    impl DatabaseError for StubDbError {
        fn message(&self) -> &str {
            self.0
        }
        fn code(&self) -> Option<Cow<'_, str>> {
            Some(Cow::Borrowed(self.0))
        }
        fn kind(&self) -> ErrorKind {
            ErrorKind::Other
        }
        fn as_error(&self) -> &(dyn std::error::Error + Send + Sync + 'static) {
            self
        }
        fn as_error_mut(&mut self) -> &mut (dyn std::error::Error + Send + Sync + 'static) {
            self
        }
        fn into_error(self: Box<Self>) -> Box<dyn std::error::Error + Send + Sync + 'static> {
            self
        }
    }

    let map = |code| ReadError::from(sqlx::Error::Database(Box::new(StubDbError(code))));
    assert_eq!(map("42501"), ReadError::Denied);
    for code in ["40001", "40P01", "23505", "23503", "23P01", "PT409"] {
        assert_eq!(map(code), ReadError::Conflict, "code {code}");
    }
    for code in ["22023", "22P02", "23502", "23514"] {
        assert_eq!(map(code), ReadError::BadRequest, "code {code}");
    }
    assert_eq!(map("99999"), ReadError::Unavailable);
}

/// Write routes that wait on a tenant, course, taxonomy, or `pg_advisory_xact_lock`
/// gate must run under `READ COMMITTED` (`Isolation::Fresh`) so retries observe rows
/// committed by the previous lock holder instead of failing on a stale `SERIALIZABLE`
/// snapshot. Routes with explicit `SERIALIZABLE` snapshot/predicate contracts
/// (`academy_ensure_course_chat`, `set_calendar_invitation`, and retry-loop batch
/// commands) remain on `Isolation::Write`.
fn requires_fresh_isolation(path: &str) -> bool {
    matches!(
        path,
        "/rpc/academy_assign_course_instructor"
            | "/rpc/academy_course_material_action"
            | "/rpc/academy_create_course_draft"
            | "/rpc/academy_create_organisation"
            | "/rpc/academy_learning_action"
            | "/rpc/academy_release_course_instructor"
            | "/rpc/academy_reserve_invitation_delivery_retry"
            | "/rpc/academy_set_course_capacity"
            | "/rpc/acknowledge_course_instructions"
            | "/rpc/add_company_class_note"
            | "/rpc/add_forum_post"
            | "/rpc/add_resource_comment"
            | "/rpc/apply_customer_invoice_credit_note"
            | "/rpc/apply_job_direct_edit"
            | "/rpc/apply_json_calendar_commands"
            | "/rpc/apply_work_template"
            | "/rpc/assign_company_participant_courses"
            | "/rpc/assignment_change_action"
            | "/rpc/cancel_own_course_enrolment"
            | "/rpc/claim_job"
            | "/rpc/claim_replacement"
            | "/rpc/clear_administration_activity"
            | "/rpc/clear_personal_chat"
            | "/rpc/complete_readiness_task"
            | "/rpc/confirm_course_closeout"
            | "/rpc/confirm_course_sessions"
            | "/rpc/confirm_course_without_exam"
            | "/rpc/confirm_customer_delivery"
            | "/rpc/confirm_training_block_assignment"
            | "/rpc/copy_training_course"
            | "/rpc/course_competency_action"
            | "/rpc/course_creator_draft_action"
            | "/rpc/course_h5p_collection_import"
            | "/rpc/course_h5p_question_import"
            | "/rpc/course_workspace_action"
            | "/rpc/create_account_organisation"
            | "/rpc/create_accounting_export"
            | "/rpc/create_chat_group"
            | "/rpc/create_client_request"
            | "/rpc/create_client_request_with_brief"
            | "/rpc/create_dm"
            | "/rpc/create_forum_thread"
            | "/rpc/create_my_personal_event_series"
            | "/rpc/create_support_ticket"
            | "/rpc/decide_company_assignment_change"
            | "/rpc/delete_chat_archive"
            | "/rpc/edit_forum_post"
            | "/rpc/edit_message"
            | "/rpc/edit_message_with_mentions"
            | "/rpc/enrol_learning_program"
            | "/rpc/ensure_general_chat"
            | "/rpc/escalate_training_issue"
            | "/rpc/import_chat_archive"
            | "/rpc/import_chat_message_drafts"
            | "/rpc/import_course_session_attendance"
            | "/rpc/import_my_calendar"
            | "/rpc/import_training_blocks"
            | "/rpc/issue_account_api_token"
            | "/rpc/job_publication_action"
            | "/rpc/learning_portfolio_command"
            | "/rpc/lecturer_expense_action"
            | "/rpc/manage_announcement"
            | "/rpc/manage_chat_member"
            | "/rpc/manage_client_organisation"
            | "/rpc/manage_course_enrolment"
            | "/rpc/manage_enquiry"
            | "/rpc/manage_job_offer"
            | "/rpc/manual_assign_job"
            | "/rpc/manual_assign_job_with_exception"
            | "/rpc/mark_course_day_prepared"
            | "/rpc/mark_course_exam_prepared"
            | "/rpc/move_chat_pin"
            | "/rpc/plan_course_series"
            | "/rpc/propose_job_substitution"
            | "/rpc/record_customer_invoice_payment"
            | "/rpc/record_customer_invoice_refund"
            | "/rpc/record_invoice_payment"
            | "/rpc/register_customer_credit_note"
            | "/rpc/register_customer_invoice"
            | "/rpc/register_push_device"
            | "/rpc/remove_job_view"
            | "/rpc/repeat_client_request"
            | "/rpc/replace_job_lecturer"
            | "/rpc/report_assignment_sick_day"
            | "/rpc/report_forum_post"
            | "/rpc/request_company_participant_link"
            | "/rpc/request_replacement"
            | "/rpc/reserve_academy_account"
            | "/rpc/reserve_academy_answer_key_pdf"
            | "/rpc/reserve_academy_attendance_pdf"
            | "/rpc/reserve_academy_course_chat_file"
            | "/rpc/reserve_academy_course_material"
            | "/rpc/reserve_academy_student_exam_pdf"
            | "/rpc/reserve_account_creation"
            | "/rpc/reserve_account_invitation"
            | "/rpc/reserve_class_participant_invitation"
            | "/rpc/reserve_company_participant_invitation"
            | "/rpc/reserve_course_assignment_submission"
            | "/rpc/reserve_course_chat_document"
            | "/rpc/reserve_course_exam_submission"
            | "/rpc/reserve_course_h5p_package"
            | "/rpc/reserve_course_scorm_package"
            | "/rpc/reserve_course_submission"
            | "/rpc/reserve_document"
            | "/rpc/reserve_expense_receipt"
            | "/rpc/reserve_invitation_delivery_retry"
            | "/rpc/reserve_learning_portfolio_evidence"
            | "/rpc/reserve_message_document"
            | "/rpc/reserve_organisation_contract"
            | "/rpc/reserve_participant_account_creation"
            | "/rpc/respond_to_training_block"
            | "/rpc/restore_personal_material"
            | "/rpc/reuse_course_material"
            | "/rpc/reverse_customer_invoice_credit_note"
            | "/rpc/reverse_customer_invoice_payment"
            | "/rpc/reverse_customer_invoice_refund"
            | "/rpc/review_company_invoice_intake"
            | "/rpc/review_delivery"
            | "/rpc/revise_course_series"
            | "/rpc/revoke_account_api_token"
            | "/rpc/save_assignment_change"
            | "/rpc/save_company_dispatch_class"
            | "/rpc/save_company_dispatch_settings"
            | "/rpc/save_company_participant_profile"
            | "/rpc/save_course_quiz_draft"
            | "/rpc/save_course_session_attendance"
            | "/rpc/save_course_teaching_outline"
            | "/rpc/save_delivery_draft"
            | "/rpc/save_document_organisation"
            | "/rpc/save_job_briefing"
            | "/rpc/save_job_class_rating"
            | "/rpc/save_job_view"
            | "/rpc/save_knowledge_category"
            | "/rpc/save_learning_program"
            | "/rpc/save_lecturer_matching_preferences"
            | "/rpc/save_managed_profile"
            | "/rpc/save_organisation"
            | "/rpc/save_organisation_assignment_customer_settings"
            | "/rpc/save_organisation_contact"
            | "/rpc/save_readiness_settings"
            | "/rpc/save_readiness_task"
            | "/rpc/save_taxonomy_topic"
            | "/rpc/save_wiki_page"
            | "/rpc/save_work_task"
            | "/rpc/send_chat_reply"
            | "/rpc/send_message"
            | "/rpc/send_message_with_mentions"
            | "/rpc/set_account_api_access"
            | "/rpc/set_account_roles"
            | "/rpc/set_account_roles_checked"
            | "/rpc/set_account_roles_with_organisation"
            | "/rpc/set_chat_pin"
            | "/rpc/set_chat_retention_policy"
            | "/rpc/set_chat_topic_message_pin"
            | "/rpc/set_company_lms_activation"
            | "/rpc/set_company_participant_class"
            | "/rpc/set_company_participant_reference"
            | "/rpc/set_company_premium"
            | "/rpc/set_course_access_prepared"
            | "/rpc/set_course_class"
            | "/rpc/set_job_status"
            | "/rpc/set_lecturer_expertise"
            | "/rpc/set_roles_with_participant_company"
            | "/rpc/set_takeover_exemption"
            | "/rpc/set_taxonomy_topic_archived"
            | "/rpc/set_training_module_qualification"
            | "/rpc/set_user_active"
            | "/rpc/sign_course_lesson_log"
            | "/rpc/start_course_quiz_pool"
            | "/rpc/start_learning_program_course"
            | "/rpc/submit_company_invoice_intake"
            | "/rpc/submit_delivery"
            | "/rpc/submit_exception_invoice"
            | "/rpc/submit_invoice"
            | "/rpc/submit_invoice_series_entry"
            | "/rpc/training_offer_creator_draft_action"
            | "/rpc/update_support_ticket"
    )
}

#[cfg(test)]
#[test]
fn advisory_lock_routes_use_fresh_isolation() {
    for path in [
        "/rpc/record_invoice_payment",
        "/rpc/save_delivery_draft",
        "/rpc/lecturer_expense_action",
        "/rpc/create_accounting_export",
        "/rpc/submit_company_invoice_intake",
        "/rpc/review_company_invoice_intake",
        "/rpc/register_customer_invoice",
        "/rpc/register_customer_credit_note",
        "/rpc/apply_customer_invoice_credit_note",
        "/rpc/reverse_customer_invoice_credit_note",
        "/rpc/record_customer_invoice_payment",
        "/rpc/reverse_customer_invoice_payment",
        "/rpc/record_customer_invoice_refund",
        "/rpc/reverse_customer_invoice_refund",
        "/rpc/academy_assign_course_instructor",
        "/rpc/academy_release_course_instructor",
        "/rpc/sign_course_lesson_log",
        "/rpc/save_course_session_attendance",
        "/rpc/manage_job_offer",
        "/rpc/send_message",
        "/rpc/send_message_with_mentions",
        "/rpc/send_chat_reply",
        "/rpc/edit_message",
        "/rpc/edit_message_with_mentions",
        "/rpc/add_forum_post",
        "/rpc/acknowledge_course_instructions",
        "/rpc/complete_readiness_task",
        "/rpc/save_readiness_task",
        "/rpc/save_readiness_settings",
    ] {
        assert!(requires_fresh_isolation(path), "expected Fresh for {path}");
    }
    for path in [
        "/rpc/academy_ensure_course_chat",
        "/rpc/set_calendar_invitation",
        "/rpc/company_import_course_json",
        "/rpc/company_import_course_json_batch_item",
        "/rpc/course_catalogue_json_apply",
        "/rpc/platform_json_plan",
    ] {
        assert!(
            !requires_fresh_isolation(path),
            "expected Serializable for {path}"
        );
    }
}

#[derive(Clone)]
pub struct InvoiceRepository {
    reader: PgPool,
    writer: Option<PgPool>,
    chat_keys: Option<PgPool>,
    chat_key_cache: Option<std::sync::Arc<chat::KeyCache>>,
    xapi_key: Option<PgPool>,
    deletion: Option<PgPool>,
}

const MAX_INVOICES: usize = 10000;
const MAX_PAYMENTS: usize = 50000;
type Fact = (String, String, String, String, Vec<String>, String);

// Keep the SQL limited to session setup, authorization and row selection.
// Serde accepts positional sequences for derived structs. RPC requests
// always require an object so a reordered body cannot change its meaning.
fn arguments<'a, T: serde::Deserialize<'a>>(body: &'a [u8]) -> Option<T> {
    if body.iter().copied().find(|c| !c.is_ascii_whitespace()) != Some(b'{') {
        return None;
    }
    serde_json::from_slice(body).ok()
}
fn no_arguments(body: &[u8]) -> Option<()> {
    #[derive(serde::Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Empty {}
    arguments::<Empty>(body).map(|_| ())
}

/// Snapshot of a single SQLx PostgreSQL pool's live capacity and usage.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PoolStats {
    pub size: u32,
    pub num_idle: usize,
    pub max_connections: u32,
}

impl PoolStats {
    fn from_pool(pool: &PgPool) -> Self {
        Self {
            size: pool.size(),
            num_idle: pool.num_idle(),
            max_connections: pool.options().get_max_connections(),
        }
    }
}

/// Snapshot of all configured pools owned by an [`InvoiceRepository`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RepositoryPoolStats {
    pub reader: PoolStats,
    pub writer: Option<PoolStats>,
    pub chat_keys: Option<PoolStats>,
    pub xapi_key: Option<PoolStats>,
    pub deletion: Option<PoolStats>,
}

mod session_dao;
impl InvoiceRepository {
    /// Use a dedicated NOINHERIT login whose only membership is authenticated.
    /// Reject privileged or unrelated roles on every new physical connection.
    pub async fn connect(options: PgConnectOptions, connections: u32) -> Result<Self, ReadError> {
        let min_connections = if cfg!(test) { 0 } else { 4.min(connections) };
        Self::connect_with_min(options, connections, min_connections).await
    }

    /// Use a dedicated NOINHERIT command login with no idle baseline connections.
    pub async fn connect_writer(
        options: PgConnectOptions,
        connections: u32,
    ) -> Result<Self, ReadError> {
        Self::connect_with_min(options, connections, 0).await
    }

    async fn connect_with_min(
        options: PgConnectOptions,
        connections: u32,
        min_connections: u32,
    ) -> Result<Self, ReadError> {
        if !(1..=20).contains(&connections) {
            return Err(ReadError::Invalid);
        }
        let pool = PgPoolOptions::new()
            .max_connections(connections)
            .min_connections(min_connections)
            .acquire_timeout(Duration::from_secs(3))
            .idle_timeout(Some(Duration::from_secs(1800)))
            .max_lifetime(Some(Duration::from_secs(1800)))
            .test_before_acquire(false)
            .after_connect(|conn, _| {
                Box::pin(async move {
                    let safe: bool = session_dao::validate(conn).await?;
                    if !safe {
                        return Err(sqlx::Error::Protocol("invalid finance reader".into()));
                    }
                    Ok(())
                })
            })
            .connect_with(options)
            .await?;
        Ok(Self {
            reader: pool,
            writer: None,
            chat_keys: None,
            chat_key_cache: None,
            xapi_key: None,
            deletion: None,
        })
    }

    pub fn with_commands(mut self, commands: Self) -> Self {
        self.writer = Some(commands.reader);
        self
    }

    /// Publish a best-effort revocation wakeup on `luminovia_auth_revoke`.
    pub async fn emit_auth_revoke(&self, payload: &str) -> Result<(), sqlx::Error> {
        let mut conn = self.reader.acquire().await?;
        crate::storage::emit_pg_notify(&mut conn, "luminovia_auth_revoke", payload).await
    }

    /// Publish a best-effort cache invalidation wakeup on `luminovia_cache_invalidate`.
    pub async fn emit_cache_invalidate(&self, payload: &str) -> Result<(), sqlx::Error> {
        let mut conn = self.reader.acquire().await?;
        crate::storage::emit_pg_notify(&mut conn, "luminovia_cache_invalidate", payload).await
    }

    /// List failed webhook deliveries scoped to the caller's authorized company hooks.
    pub async fn list_webhook_dlq(
        &self,
        session: &InvoiceSession,
        company_id: &str,
        subscription_id: Option<&str>,
        limit: usize,
    ) -> Result<Vec<WebhookDlqEntry>, ComplianceDaoError> {
        platform_compliance_dao::list_webhook_dlq(self, session, company_id, subscription_id, limit)
            .await
    }

    /// Replay up to `MAX_DLQ_REPLAY_IDS` failed webhook deliveries for authorized company hooks.
    pub async fn replay_webhook_dlq(
        &self,
        session: &InvoiceSession,
        company_id: &str,
        subscription_id: Option<&str>,
        delivery_ids: &[String],
    ) -> Result<WebhookDlqReplayOutcome, ComplianceDaoError> {
        platform_compliance_dao::replay_webhook_dlq(
            self,
            session,
            company_id,
            subscription_id,
            delivery_ids,
        )
        .await
    }

    /// Collect self-scoped GDPR export sections for the authenticated actor.
    pub async fn collect_gdpr_self_export_sections(
        &self,
        session: &InvoiceSession,
    ) -> std::collections::BTreeMap<String, serde_json::Value> {
        platform_compliance_dao::collect_gdpr_self_export_sections(self, session).await
    }

    /// Record a best-effort audit entry for a validated GDPR deletion request.
    pub async fn record_gdpr_deletion_audit(
        &self,
        session: &InvoiceSession,
        request_id: &str,
        confirmation_phrase: &str,
        reason_chars: usize,
    ) -> bool {
        platform_compliance_dao::record_gdpr_deletion_audit(
            self,
            session,
            request_id,
            confirmation_phrase,
            reason_chars,
        )
        .await
    }

    /// List active sessions for the authenticated actor with a `current_only` fallback.
    pub async fn list_auth_sessions(&self, session: &InvoiceSession) -> AuthSessionsOutcome {
        platform_compliance_dao::list_auth_sessions(self, session).await
    }

    /// Revoke caller-owned session(s) when `auth.sessions` is writable by the command login.
    pub async fn revoke_auth_sessions(
        &self,
        session: &InvoiceSession,
        target_session_id: Option<&str>,
        revoke_others: bool,
    ) -> AuthSessionRevokeOutcome {
        platform_compliance_dao::revoke_auth_sessions(
            self,
            session,
            target_session_id,
            revoke_others,
        )
        .await
    }

    /// Return live size, idle count, and maximum capacity for every configured pool.
    pub fn pool_stats(&self) -> RepositoryPoolStats {
        RepositoryPoolStats {
            reader: PoolStats::from_pool(&self.reader),
            writer: self.writer.as_ref().map(PoolStats::from_pool),
            chat_keys: self.chat_keys.as_ref().map(PoolStats::from_pool),
            xapi_key: self.xapi_key.as_ref().map(PoolStats::from_pool),
            deletion: self.deletion.as_ref().map(PoolStats::from_pool),
        }
    }

    async fn scoped(
        &self,
        session: &InvoiceSession,
        all: bool,
        path: &'static str,
    ) -> Result<sqlx::Transaction<'static, sqlx::Postgres>, ReadError> {
        self.transaction(session, all, path, false).await
    }

    async fn transaction(
        &self,
        session: &InvoiceSession,
        all: bool,
        path: &'static str,
        write: bool,
    ) -> Result<sqlx::Transaction<'static, sqlx::Postgres>, ReadError> {
        self.request_transaction(session, all, path, write, false)
            .await
    }

    async fn request_transaction(
        &self,
        session: &InvoiceSession,
        all: bool,
        path: &'static str,
        write: bool,
        locked_import: bool,
    ) -> Result<sqlx::Transaction<'static, sqlx::Postgres>, ReadError> {
        parse_uuid_bytes(&session.session_id).map_err(|_| ReadError::Denied)?;
        let (pool, isolation) = if write {
            (
                self.writer.as_ref().ok_or(ReadError::Unavailable)?,
                // Read fresh facts after waiting for a tenant, course,
                // taxonomy, or advisory lock, including spreadsheet row commands.
                if locked_import || requires_fresh_isolation(path) {
                    session_dao::Isolation::Fresh
                } else {
                    session_dao::Isolation::Write
                },
            )
        } else {
            (&self.reader, session_dao::Isolation::Read)
        };
        let timeout_ms = if matches!(
            path,
            "/rpc/import_course_json"
                | "/rpc/import_course_json_batch_item"
                | "/rpc/company_import_course_json"
                | "/rpc/company_import_course_json_batch_item"
                | "/rpc/platform_json_plan"
                | "/rpc/course_json_batch_existing"
                | "/rpc/course_json_export"
                | "/rpc/course_catalogue_json_apply"
                | "/rpc/import_training_blocks"
                | "/rpc/import_table_row"
                | "/rpc/reserve_document"
        ) {
            "15000ms"
        } else {
            "8000ms"
        };
        let id = session.actor.to_string();
        let claims = serde_json::json!({"sub":id,"role":"authenticated","aal":session.assurance,"session_id":session.session_id}).to_string();
        let mut tx = session_dao::begin_request(pool, isolation, timeout_ms, claims, path).await?;
        access::authorize(&mut tx, &id, path, all).await?;
        Ok(tx)
    }

    pub async fn overview(&self, session: InvoiceSession, all: bool) -> Result<Vec<u8>, ReadError> {
        let mut tx = self
            .scoped(&session, all, "/rpc/invoice_history_overview")
            .await?;
        let owner = (!all).then(|| session.actor.to_string());
        let invoices = session_dao::invoices(&mut tx, owner.as_deref()).await?;
        if invoices.len() > MAX_INVOICES {
            return Err(ReadError::TooLarge);
        }
        let payments = session_dao::payments(&mut tx, owner.as_deref()).await?;
        if payments.len() > MAX_PAYMENTS {
            return Err(ReadError::TooLarge);
        }
        tx.commit().await?;
        tokio::task::spawn_blocking(move || project(&invoices, &payments))
            .await
            .map_err(|_| ReadError::Unavailable)?
            .ok_or(ReadError::Invalid)
    }
    pub async fn close(&self) {
        self.reader.close().await;
        if let Some(pool) = &self.deletion {
            pool.close().await;
        }
        if let Some(pool) = &self.xapi_key {
            pool.close().await;
        }
        if let Some(cache) = &self.chat_key_cache {
            cache.clear().await;
        }
        if let Some(pool) = &self.chat_keys {
            pool.close().await;
        }
        if let Some(writer) = &self.writer {
            writer.close().await;
        }
    }
}

fn project(rows: &[Fact], receipts: &[(String, String)]) -> Option<Vec<u8>> {
    let labels: Vec<Vec<_>> = rows
        .iter()
        .map(|r| r.4.iter().map(String::as_str).collect())
        .collect();
    let invoices = rows
        .iter()
        .zip(&labels)
        .map(|(r, l)| decode_invoice(&r.0, &r.1, &r.2, &r.3, l, &r.5))
        .collect::<Option<Vec<_>>>()?;
    let payments = receipts
        .iter()
        .map(|(id, value)| {
            Some(Payment {
                invoice_id: u128::from_be_bytes(parse_uuid_bytes(id).ok()?),
                amount_cents: invoice_cents(value)?,
                voided: false,
            })
        })
        .collect::<Option<Vec<_>>>()?;
    encode(&invoices, &payments)
}
mod request_keys {
    //! Compatibility with the stored UUID keys generated from domain-prefixed text.
    //! Preserve all 128 digest bits, including the original version and variant bits.
    //! This is a replay key, never a credential or authenticator.
    use md5::{Digest, Md5};

    pub(super) fn stable(input: &str) -> String {
        format_id(&fingerprint(input.as_bytes()))
    }

    /// Fresh identifiers for commands that need a key before writing a row.
    /// Entropy failures abort the command. Do not substitute a predictable key.
    pub(super) fn fresh() -> Result<String, super::ReadError> {
        let mut bytes = [0u8; 16];
        getrandom::fill(&mut bytes).map_err(|_| super::ReadError::Unavailable)?;
        bytes[6] = (bytes[6] & 0x0f) | 0x40;
        bytes[8] = (bytes[8] & 0x3f) | 0x80;
        Ok(format_id(&format!("{:032x}", u128::from_be_bytes(bytes))))
    }
    fn format_id(hex: &str) -> String {
        format!(
            "{}-{}-{}-{}-{}",
            &hex[..8],
            &hex[8..12],
            &hex[12..16],
            &hex[16..20],
            &hex[20..]
        )
    }

    pub(super) fn fingerprint(source: &[u8]) -> String {
        luminovia_domain::hex::encode_lower(Md5::digest(source).as_slice())
    }

    /// API, integration and launch secrets use a full 256 bits of OS entropy.
    /// Never derive these from the deterministic replay keys above.
    pub(super) fn secret() -> Result<String, super::ReadError> {
        let mut bytes = zeroize::Zeroizing::new([0u8; 32]);
        getrandom::fill(bytes.as_mut()).map_err(|_| super::ReadError::Unavailable)?;
        Ok(luminovia_domain::hex::encode_lower(bytes.as_ref()))
    }
}
