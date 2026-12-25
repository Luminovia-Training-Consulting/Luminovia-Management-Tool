//! Explicit producers of Internal notifications. No recipient data leaves
//! this transaction. Academy and non-opted-in producers retain their hooks.
use super::{ReadError, mail_worker::recipient::categories, period::bounded};
use sqlx::{PgConnection, Row};
mod assignment {
    //! Use the source command's validated snapshots. The outbox needs a state
    //! label, never a second grant to read private proposal or invoice documents.
    use serde_json::Value;
    #[derive(Clone, Copy)]
    pub(in crate::invoice_repository) enum Assignment {
        Applied,
        Rejected,
        Rescheduled,
        Cancelled,
    }
    impl Assignment {
        pub(in crate::invoice_repository) fn approved(original: &Value, proposal: &Value) -> Self {
            if proposal.get("cancel").and_then(Value::as_bool) == Some(true) {
                Self::Cancelled
            } else if proposal.get("retire_session_id").is_some()
                || original.get("sessions") != proposal.get("sessions")
            {
                Self::Rescheduled
            } else {
                Self::Applied
            }
        }
        /// Company edits contain changed fields only, already normalized by
        /// the proposal command and matched to the original source fingerprint.
        pub(in crate::invoice_repository) fn patch(snapshot: &Value, patch: &Value) -> Self {
            if patch.get("sessions").is_some()
                || patch.get("retire_session_id").is_some()
                || patch.get("cancel").and_then(Value::as_bool) == Some(true)
            {
                Self::approved(snapshot, patch)
            } else {
                Self::Applied
            }
        }
        pub(super) fn label(self) -> &'static str {
            match self {
                Self::Applied => "applied",
                Self::Rejected => "rejected",
                Self::Rescheduled => "rescheduled",
                Self::Cancelled => "cancelled",
            }
        }
    }
}
mod batch_dao;
mod dao;
pub(super) use assignment::Assignment;

type Result<T> = std::result::Result<T, ReadError>;
const INVALID: ReadError = ReadError::Invalid;
pub(super) enum Notice<'a> {
    Invoice {
        owner: &'a str,
        kind: &'a str,
    },
    Contract(&'a str),
    Claim(&'a str),
    Client(Assignment),
    Correction(Assignment),
    Release {
        kind: &'a str,
        people: &'a [String],
    },
    Closed {
        user: &'a str,
    },
    Handoff {
        kind: &'a str,
        people: &'a [&'a str],
    },
    Market {
        kind: &'a str,
        people: &'a [String],
    },
    Appeal,
    AppealDecision {
        user: &'a str,
    },
    Reopened {
        people: &'a [String],
    },
    Mention {
        people: &'a [&'a str],
    },
    Chat,
    Reply,
    Feedback {
        user: &'a str,
    },
    Broadcast,
    Closeout {
        user: &'a str,
    },
    Task {
        user: &'a str,
    },
    Invitation {
        user: &'a str,
    },
    Managers {
        kind: &'a str,
        people: &'a [String],
    },
    Teacher {
        kind: &'a str,
        claim: &'a str,
    },
}
impl Notice<'_> {
    fn source(&self) -> (&'static str, &str) {
        match self {
            Self::Release { kind, .. } => ("release", kind),
            Self::Closed { .. } => ("closed", "substitution_closed"),
            Self::Handoff { kind, .. } => ("handoff", kind),
            Self::Market { kind, .. } => ("market", kind),
            Self::Appeal => ("appeal", "course_assignment_removal_appeal"),
            Self::AppealDecision { .. } => ("appeal", "claim_cancelled"),
            Self::Reopened { .. } => ("lifecycle", "job_reopened"),
            Self::Mention { .. } => ("chat", "chat_message"),
            Self::Chat => ("chat", "chat_message"),
            Self::Reply => ("forum", "forum_reply"),
            Self::Feedback { .. } => ("feedback", "course_assignment_feedback"),
            Self::Broadcast => ("announcement", "portal_announcement"),
            Self::Closeout { .. } => ("progress", "task_assigned"),
            Self::Task { .. } => ("task", "task_assigned"),
            Self::Invitation { .. } => ("invitation", "calendar_invitation"),
            Self::Managers { kind, .. } => ("manager", kind),
            Self::Teacher { kind, .. } => ("teacher", kind),

            Self::Invoice { kind, .. } => ("invoice", kind),
            Self::Contract(_) => ("contract", "contract_available"),
            Self::Claim(_) => ("claim", "claim_confirmed"),
            Self::Client(_) => ("proposal", "assignment_change"),
            Self::Correction(_) => ("correction", "assignment_change"),
        }
    }

    /// The caller supplies only the resource and a typed origin. Its existing
    /// command view still validates every recipient. A rejected or suppressed
    /// insertion never manufactures a queue occurrence.
    pub(super) async fn insert(self, db: &mut PgConnection, resource: &str) -> Result<()> {
        let (origin, kind) = self.source();
        let optional = super::notice_policy::optional(kind);
        let selected = if optional {
            let targets: &[String] = match &self {
                Self::Release { people, .. } | Self::Reopened { people } => people,
                _ => &[],
            };
            let ids = match &self {
                Self::Mention { people } => {
                    super::notice_policy::chat(db, resource, Some(people)).await?
                }
                Self::Chat => super::notice_policy::chat(db, resource, None).await?,
                _ => super::notice_policy::recipients(db, origin, kind, resource, targets).await?,
            };
            if ids.is_empty() {
                return super::notice_policy::finish(db).await;
            }
            ids
        } else {
            Vec::new()
        };
        let native = dao::enable_native_notice(db, origin, kind, resource).await?;

        let rows =
            dao::insert(db, &self, resource, optional.then_some(selected.as_slice())).await?;
        if optional {
            super::notice_policy::finish(db).await?;
        }
        if !native {
            return Ok(());
        }
        // End the trigger exception immediately after this one INSERT. Batch
        // access is now bound to the returned primary keys and source view.
        let ids = rows
            .iter()
            .map(|(id, _)| id.as_str())
            .collect::<Vec<_>>()
            .join(",");
        dao::restrict_to_receipts(db, ids).await?;
        let inserted_ids = rows.iter().map(|(id, _)| id.clone()).collect::<Vec<_>>();
        if !rows.is_empty() && categories(kind).1 != "never" {
            let assignment = match &self {
                Self::Client(value) | Self::Correction(value) => Some(*value),
                _ => None,
            };
            enqueue(db, kind, rows, assignment).await?;
        }
        if !inserted_ids.is_empty() {
            batch_dao::notify_portal_events(db, &inserted_ids).await?;
        }
        dao::finish(db).await
    }
}
async fn enqueue(
    db: &mut PgConnection,
    kind: &str,
    rows: Vec<(String, String)>,
    assignment: Option<Assignment>,
) -> Result<()> {
    let mut expected = rows
        .into_iter()
        .collect::<std::collections::BTreeMap<_, _>>();
    let mut mail = vec![];
    let mut push = vec![];
    let (_, category) = categories(kind);
    // Unlike dispatch, enqueue does not check quiet hours, subscription
    // credentials or current resource accessibility.
    let facts = dao::facts(db).await?;
    for r in facts {
        let id: String = r.try_get("id")?;
        if expected.remove(&id).as_deref() != Some(r.try_get::<&str, _>("created_at")?) {
            return Err(INVALID);
        }
        let yes = |name: &str| r.try_get::<Option<bool>, _>(name).map(|v| v == Some(true));
        let has_preferences = yes("has_preferences")?;
        let transactional_claim_mail = kind == "claim_confirmed";
        // Only the current notice category is visible.
        if !has_preferences {
            if transactional_claim_mail {
                mail.push(id);
            }
            continue;
        }
        if !match category {
            "always" => true,
            "invoices" | "events" | "chat" | "forum" | "job_updates" | "reminders" => {
                yes(category)?
            }
            _ => return Err(INVALID),
        } {
            continue;
        }
        if transactional_claim_mail
            || super::mail_worker::email_enabled(
                yes("email_enabled")?,
                r.try_get::<Option<i32>, _>("version")?,
                yes("operational")?,
            )
        {
            mail.push(id.clone());
        }
        push.push(id);
    }
    if !expected.is_empty() {
        return Err(INVALID);
    }
    if mail.is_empty() && push.is_empty() {
        return Ok(());
    }
    let allowed = super::consent_effects::Source::Native
        .select(db, kind, &mail, &push)
        .await?;
    batch_dao::queue(db, allowed, assignment).await?;
    super::consent_effects::finish(db).await
}
