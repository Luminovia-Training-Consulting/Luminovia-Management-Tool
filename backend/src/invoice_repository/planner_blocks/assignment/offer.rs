//! Admission for an imported block. The caller and the selected teacher
//! can differ on a moderated assignment. No policy bits leave this module.
use super::{PgRow, Result, Row, Timestamp, stamp};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Access {
    Unavailable,
    Interest,
    Reserve,
    SelfClaim,
}

impl Access {
    pub(super) fn label(self) -> &'static str {
        match self {
            Self::Unavailable => "unavailable",
            Self::Interest => "interest",
            Self::Reserve => "reserve",
            Self::SelfClaim => "self_claim",
        }
    }
}

struct Audience<'a> {
    own: bool,
    unblocked: bool,
    restricted: bool,
    confirmed: bool,
    company_internal: Option<bool>,
    own_lecturers_only: Option<bool>,
    company_teacher: bool,
    plan_state: Option<&'a str>,
    audience: Option<&'a str>,
    selection_ends_at: Option<Timestamp>,
    invited: bool,
}

impl Audience<'_> {
    fn allows(&self, now: Timestamp) -> bool {
        if self.own {
            return self.unblocked;
        }
        if self.restricted {
            return false;
        }
        if self.confirmed {
            return true;
        }
        // Only explicitly public jobs can bypass the company roster.
        if !self.company_teacher
            && (self.company_internal != Some(false) || self.own_lecturers_only != Some(false))
        {
            return false;
        }
        if !matches!(self.plan_state, Some("active" | "expired")) {
            return true;
        }
        let open = self.selection_ends_at.is_some_and(|end| now < end);
        match self.audience {
            Some("selected") => open && self.invited,
            Some("priority") => !open || self.invited,
            _ => true,
        }
    }
}

fn time(row: &PgRow, field: &str) -> Result<Option<Timestamp>> {
    row.try_get::<Option<&str>, _>(field)?
        .map(stamp)
        .transpose()
}

pub(super) fn access(row: &PgRow, now: Timestamp) -> Result<Access> {
    if row.try_get::<&str, _>("status")? != "published"
        || !row.try_get::<bool, _>("authorized_publication")?
        || time(row, "claim_deadline")?.is_some_and(|end| end <= now)
        || time(row, "starts_at")?.is_some_and(|start| start <= now)
    {
        return Ok(Access::Unavailable);
    }
    let audience = Audience {
        own: row.try_get("own")?,
        unblocked: row.try_get("unblocked")?,
        restricted: row.try_get("restricted")?,
        confirmed: row.try_get("confirmed")?,
        company_internal: row.try_get("company_internal")?,
        own_lecturers_only: row.try_get("own_lecturers_only")?,
        company_teacher: row.try_get("company_teacher")?,
        plan_state: row.try_get("plan_state")?,
        audience: row.try_get("audience")?,
        selection_ends_at: time(row, "selection_ends_at")?,
        invited: row.try_get("invited")?,
    };
    if !audience.allows(now) {
        return Ok(Access::Unavailable);
    }
    if row.try_get::<bool, _>("provisional")? {
        return Ok(Access::Interest);
    }
    Ok(match row.try_get::<Option<&str>, _>("qualification")? {
        Some("completed") => Access::SelfClaim,
        Some("qualified") => Access::Reserve,
        _ => Access::Interest,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn public() -> Audience<'static> {
        Audience {
            own: false,
            unblocked: true,
            restricted: false,
            confirmed: false,
            company_internal: Some(false),
            own_lecturers_only: Some(false),
            company_teacher: false,
            plan_state: Some("active"),
            audience: Some("selected"),
            selection_ends_at: Some(Timestamp::UNIX_EPOCH),
            invited: false,
        }
    }
    #[test]
    fn exclusive_invitation_and_priority_observe_exact_deadline() {
        let before = Timestamp::from_microsecond(-1).unwrap();
        let end = Timestamp::UNIX_EPOCH;
        for state in ["active", "expired"] {
            let mut a = Audience {
                plan_state: Some(state),
                ..public()
            };
            assert!(!a.allows(before));
            a.invited = true;
            assert!(a.allows(before));
            assert!(!a.allows(end));
            a.invited = false;
            a.audience = Some("priority");
            assert!(!a.allows(before));
            assert!(a.allows(end));
            a.selection_ends_at = None;
            assert!(a.allows(before));
            a.audience = Some("selected");
            assert!(!a.allows(before));
        }
    }
    #[test]
    fn manager_access_never_substitutes_for_the_teachers_eligibility() {
        let now = Timestamp::UNIX_EPOCH;
        let mut a = Audience {
            company_internal: Some(true),
            plan_state: None,
            ..public()
        };
        assert!(!a.allows(now));
        a.company_teacher = true;
        assert!(a.allows(now));
        a.company_teacher = false;
        a.company_internal = None;
        assert!(!a.allows(now));
        a.confirmed = true;
        assert!(a.allows(now));
        a.restricted = true;
        assert!(!a.allows(now));
        a.own = true;
        assert!(a.allows(now));
        a.unblocked = false;
        assert!(!a.allows(now));
    }
}

#[cfg(test)]
#[tokio::test]
#[ignore = "requires a disposable PostgreSQL fixture"]
async fn bound_offer_facts_enforce_deadlines_and_all_session_starts() {
    use crate::invoice_repository::dao_fixture::{self as fixture, Kind::*};
    let mut db = fixture::begin().await;
    let view = "block_offer_facts";
    fixture::table(
        &mut db,
        view,
        &[
            ("job_id", Uuid),
            ("status", Text),
            ("authorized_publication", Boolean),
            ("provisional", Boolean),
            ("qualification", Text),
            ("own", Boolean),
            ("unblocked", Boolean),
            ("restricted", Boolean),
            ("confirmed", Boolean),
            ("company_internal", Boolean),
            ("own_lecturers_only", Boolean),
            ("company_teacher", Boolean),
            ("invited", Boolean),
            ("plan_state", Text),
            ("audience", Text),
            ("claim_deadline", Instant),
            ("starts_at", Instant),
            ("selection_ends_at", Instant),
        ],
    )
    .await;
    let key = "07b7a37e-ad8e-4e31-b9f0-40d1efeec11a";
    let other = "b61d924d-cfe2-4997-aab3-78f25d071a9a";
    let now = Timestamp::now();
    let future = now
        .checked_add(jiff::SignedDuration::from_secs(3600))
        .unwrap()
        .to_string();
    let past = now
        .checked_sub(jiff::SignedDuration::from_secs(3600))
        .unwrap()
        .to_string();
    let mut data = [
        ("job_id", key),
        ("status", "published"),
        ("authorized_publication", "true"),
        ("provisional", "false"),
        ("qualification", "qualified"),
        ("own", "false"),
        ("unblocked", "false"),
        ("restricted", "false"),
        ("confirmed", "false"),
        ("company_internal", "false"),
        ("own_lecturers_only", "false"),
        ("company_teacher", "false"),
        ("invited", "true"),
        ("plan_state", "active"),
        ("audience", "selected"),
        ("claim_deadline", future.as_str()),
        ("starts_at", future.as_str()),
        ("selection_ends_at", future.as_str()),
    ];
    assert_eq!(
        super::decision(&mut db, key).await.unwrap(),
        Access::Unavailable
    );
    fixture::row(&mut db, view, &data).await;
    assert_eq!(
        super::decision(&mut db, key).await.unwrap(),
        Access::Reserve
    );
    for (field, value) in [("job_id", other), ("selection_ends_at", past.as_str())] {
        data.iter_mut().find(|f| f.0 == field).unwrap().1 = value;
    }
    fixture::row(&mut db, view, &data).await;
    assert_eq!(
        super::decision(&mut db, other).await.unwrap(),
        Access::Unavailable
    );
    for (field, value) in [
        ("job_id", key),
        ("selection_ends_at", future.as_str()),
        ("starts_at", past.as_str()),
    ] {
        data.iter_mut().find(|f| f.0 == field).unwrap().1 = value;
    }
    fixture::row(&mut db, view, &data).await;
    assert_eq!(
        super::decision(&mut db, key).await.unwrap(),
        Access::Unavailable
    );
}
