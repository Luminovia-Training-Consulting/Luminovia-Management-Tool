use super::*;
mod offer {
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
}
mod wire_read_dao;
use offer::Access;
pub(in crate::invoice_repository) use wire_read_dao::signatures;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Response {
    p_job_id: String,
    p_action: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Confirm {
    p_job_id: String,
    p_lecturer_id: String,
    p_version: i32,
    p_request_id: String,
    p_reason: String,
}
pub(super) async fn eligibility(db: &mut PgConnection, key: &str) -> Result<&'static str> {
    Ok(decision(db, key).await?.label())
}

async fn decision(db: &mut PgConnection, key: &str) -> Result<Access> {
    let now = Timestamp::now();
    let mut slots = wire_read_dao::eligibility(db, key, None);
    let mut outcome = None;
    while let Some(row) = std::future::poll_fn(|cx| slots.as_mut().poll_next(cx)).await {
        let access = offer::access(&row?, now)?;
        if access == Access::Unavailable || outcome.is_some_and(|prior| prior != access) {
            return Ok(Access::Unavailable);
        }
        outcome = Some(access);
    }
    Ok(outcome.unwrap_or(Access::Unavailable))
}
async fn in_progress(db: &mut PgConnection, key: &str) -> Result<bool> {
    let now = Timestamp::now();
    // Two independent streams of boundaries avoid multiplying job and
    // assignment sessions. A single future match prevents a reservation.
    let mut windows = wire_read_dao::eligibility(db, key, Some(utc(now)));
    while let Some(row) = std::future::poll_fn(|cx| windows.as_mut().poll_next(cx)).await {
        let row = row?;
        if row.try_get::<bool, _>("assigned")?
            || (row.try_get::<&str, _>("status")? == "published"
                && row.try_get::<bool, _>("authorized_publication")?
                && row
                    .try_get::<Option<&str>, _>("claim_deadline")?
                    .map(stamp)
                    .transpose()?
                    .is_none_or(|t| t > now))
        {
            return Ok(true);
        }
    }
    Ok(false)
}
pub(super) async fn respond(db: &mut PgConnection, p: Response) -> Result<Value> {
    let (person, _, teacher) = actor(db).await?;
    if !teacher {
        return Err(DENIED);
    }
    let key = id(&p.p_job_id)?;
    target(db, &key).await?;
    let desired = match p.p_action.as_str() {
        "reserve" => "reserved",
        "interest" => "interested",
        _ => return Err(BAD),
    };
    crate::invoice_repository::context_dao::Lock::key(person)
        .acquire(&mut *db)
        .await?;
    crate::invoice_repository::row_dao::block_respond_job(&key)
        .optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    let access = decision(db, &key).await?;
    if access == Access::Unavailable || desired == "reserved" && access != Access::Reserve {
        return Err(DENIED);
    }
    if desired == "reserved" && in_progress(db, &key).await? {
        return Err(BAD);
    }
    let action_at = jiff::Timestamp::now().to_string();
    if wire_read_dao::respond(db, &key, desired, action_at).await? {
        audit(db, &key, desired, json!({})).await?
    }
    review::detail(db, &key).await
}
pub(super) async fn confirm(db: &mut PgConnection, p: Confirm) -> Result<Value> {
    manager(db).await?;
    let key = id(&p.p_job_id)?;
    let person = id(&p.p_lecturer_id)?;
    let token = id(&p.p_request_id)?;
    let reason = p.p_reason.trim_matches(' ');
    if !(5..=1000).contains(&reason.chars().count()) {
        return Err(BAD);
    }
    target(db, &key).await?;
    local_context!(&mut *db,
        "offer_id" => &key,
        "teacher_id" => &person,
    )
    .await?;
    crate::invoice_repository::context_dao::Lock::key(&person)
        .acquire(&mut *db)
        .await?;
    let prior: Option<(String, String, String)> =
        crate::invoice_repository::projection_dao::allocation_history_for_idempotency_key_details(
            &token,
        )
        .record_optional(&mut *db)
        .await?;
    if let Some((claim, job, status)) = prior {
        if job != key {
            return Ok(json!({"status":"idempotency_conflict"}));
        }
        wire_read_dao::approval(db, &key, &person, &token)
            .await?
            .ok_or(DENIED)?;
        return Ok(json!({"status":status,"claim_id":claim}));
    }
    let (terms, lifecycle): (i32, i32) =
        crate::invoice_repository::projection_dao::block_assign_job_for_id(&key)
            .record_optional(&mut *db)
            .await?
            .ok_or(BAD)?;
    let version: i32 =
        crate::invoice_repository::projection_dao::block_assign_import_for_job_id(&key)
            .scalar_optional(&mut *db)
            .await?
            .ok_or(BAD)?;
    if version != p.p_version {
        return Err(STALE);
    }
    match decision(db, &key).await? {
        Access::SelfClaim => (),
        Access::Reserve => {
            wire_read_dao::reserved(&mut *db, &key, &person)
                .await?
                .ok_or(DENIED)?;
        }
        _ => return Err(DENIED),
    }
    crate::invoice_repository::insert_dao::block_assign_approvals(
        &mut *db, &key, &person, &token, reason,
    )
    .await?;
    let outcome=jobs::block_manual(db,json!({"p_job_id":key,"p_lecturer_id":person,"p_terms_version":terms,"p_expected_job_version":lifecycle,"p_request_id":token})).await?;
    if outcome["status"] == "confirmed" {
        audit(
            db,
            &key,
            "assignment_confirmed",
            json!({"lecturer_id":person,"claim_id":outcome["claim_id"],"reason":reason}),
        )
        .await?;
    } else {
        wire_read_dao::remove_approval(db, &key, &person, &token).await?;
    }
    Ok(outcome)
}
