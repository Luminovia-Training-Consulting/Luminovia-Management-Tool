use super::*;
use authority::Actor;
mod course;
mod job;
#[derive(Default)]
pub(super) struct Scope(pub(super) Vec<(String, String)>);
impl Scope {
    pub(super) fn add(&mut self, table: &str, predicate: impl Into<String>) {
        self.0.push((table.to_owned(), predicate.into()));
    }
    pub(super) fn selector(&self, table: &str) -> Option<String> {
        let mut clauses = String::new();
        for (_, predicate) in self.0.iter().filter(|(t, _)| t == table) {
            if !clauses.is_empty() {
                clauses.push_str(" or ");
            }
            clauses.push('(');
            clauses.push_str(predicate);
            clauses.push(')');
        }
        (!clauses.is_empty()).then_some(clauses)
    }
    // Payments, including voided ones, are references. A payment preview
    // has its own unconditional blocker. All other roots must leave them
    // outside the scope so the normal FK scan sees every booked payment.
    pub(super) fn preserve_payments(&self, catalog: &Catalog) -> Result<()> {
        if self.0.iter().any(|(t, _)| t == "public.payment_records") {
            return Err(CHANGED);
        }
        if self.0.iter().any(|(t, _)| t == "public.invoices")
            && !catalog.references("public.invoices").any(|fk| {
                fk.child == "public.payment_records"
                    && !fk.cascade
                    && fk.join("y") == "x.invoice_id=y.id"
            })
        {
            return Err(CHANGED);
        }
        Ok(())
    }
    pub(super) fn merge(&mut self) {
        let mut positions: BTreeMap<String, usize> = BTreeMap::new();
        let mut merged: Vec<(String, String)> = Vec::new();
        for (table, predicate) in self.0.drain(..) {
            if let Some(&index) = positions.get(&table) {
                merged[index].1.push_str(" or (");
                merged[index].1.push_str(&predicate);
                merged[index].1.push(')');
            } else {
                positions.insert(table.clone(), merged.len());
                merged.push((table, format!("({predicate})")));
            }
        }
        self.0 = merged;
    }
    pub(super) fn from(&self, table: &str, col: &str) -> Option<String> {
        self.selector(table).map(|p| {
            format!(
                "x.{col} in (select scoped.id from {table} scoped where {})",
                p.replace("x.", "scoped.")
            )
        })
    }
    pub(super) async fn build(
        db: &mut PgConnection,
        c: &Catalog,
        a: &Actor,
        kind: &str,
        id: &str,
    ) -> Result<Self> {
        let id = uuid(id)?;
        let mut s = match kind {
            "account" => other::account(db, c, &id).await?,
            "document" => {
                let mut versions = Self::submission_versions(db, std::slice::from_ref(&id)).await?;
                let mut doc = Self::child(c, kind, &id, versions.remove(&id).unwrap_or_default())?;
                other::document(db, &mut doc, &id).await?;
                doc
            }
            "course_run" => course::run(db, c, a, &id).await?,
            "job" => job::run(db, c, a, &id).await?,
            "organisation" | "organisation_contact" | "course_template" => {
                entities::build(db, c, a, kind, &id).await?
            }
            "personal_event" | "availability" | "global_event" | "topic" | "announcement" => {
                Self::base(c, kind, &id)?
            }
            _ if remaining::root(kind).is_some() => remaining::scope(c, kind, &id)?,
            _ => return Err(DENIED),
        };
        if let Some(messages) = s.selector("public.messages") {
            s.add("private.chat_message_draft_imports",format!("x.first_message_id in (select message.id from public.messages message where {})",messages.replace("x.","message.")));
        }
        let mut items = Vec::new();
        if let Some(rooms) = s.selector("public.chat_rooms") {
            let rooms = format!(
                "x.room_id in (select r.id from public.chat_rooms r where {})",
                rooms.replace("x.", "r.")
            );
            s.add("private.chat_archives", &rooms);
            items.push(format!(
                "x.archive_id in (select a.id from private.chat_archives a where {})",
                rooms.replace("x.", "a.")
            ));
        }
        if let Some(m) = s.selector("public.messages") {
            items.push(format!(
                "x.message_id in (select m.id from public.messages m where {})",
                m.replace("x.", "m.")
            ));
        }
        if !items.is_empty() {
            s.add("private.chat_archive_messages", items.join(" or "));
        }
        if kind == "account" {
            s.merge();
        }
        removal::cleanup::Cleanup::include(db, &mut s).await?;
        Ok(s)
    }
    pub(super) fn base(c: &Catalog, kind: &str, id: &str) -> Result<Self> {
        let id = uuid(id)?;
        let mut s = Scope::default();
        let table = match kind {
            "course_run" => "public.course_runs",
            "job" => "public.jobs",
            "assignment" => "public.job_claims",
            "document" => "public.documents",
            "resource_comment" => "private.resource_comments",
            "chat_room" => "public.chat_rooms",
            _ => remaining::root(kind).map_or_else(|| root(kind), Ok)?,
        };
        s.add(table, format!("x.id='{id}'::uuid"));
        match kind {
            "document" => {
                s.add(
                    "public.document_versions",
                    format!("x.document_id='{id}'::uuid"),
                );
                s.add("public.profile_avatars",format!("x.document_version_id in(select id from public.document_versions where document_id='{id}'::uuid)"));
            }
            "assignment" => {
                s.add(
                    "public.assignment_sessions",
                    format!("x.claim_id='{id}'::uuid"),
                );
                s.add("public.claim_events", format!("x.claim_id='{id}'::uuid"));
                s.add("public.notifications",format!("(x.resource_id='{id}'::uuid and x.kind in('claim_confirmed','claim_cancelled')) or (x.kind='session_reminder' and x.resource_id in(select id from public.assignment_sessions where claim_id='{id}'::uuid))"));
                s.add(
                    "private.job_lifecycle_requests",
                    format!("x.result='{id}'::uuid or x.payload->>'claim_id'='{id}'"),
                );
            }
            "job" => {
                s.add("public.notifications",format!("x.resource_id='{id}'::uuid and x.kind in('job_matching','job_reopened','job_waitlist_available')"));
                s.add(
                    "private.client_course_requests",
                    format!("x.job_id='{id}'::uuid"),
                );
                s.add(
                    "private.job_commission_offers",
                    format!("x.job_id='{id}'::uuid"),
                );
                s.add(
                    "private.course_run_job_requests",
                    format!("x.job_id='{id}'::uuid"),
                );
                s.add(
                    "private.job_lifecycle_requests",
                    format!("x.result='{id}'::uuid or x.payload->>'job_id'='{id}'"),
                );
            }
            "chat_room" => {
                s.add("public.chat_members", format!("x.room_id='{id}'::uuid"));
                s.add("public.messages", format!("x.room_id='{id}'::uuid"));
                for t in ["public.message_reactions", "public.chat_message_revisions"] {
                    s.add(t,format!("x.message_id in(select id from public.messages where room_id='{id}'::uuid)"));
                }
            }
            "resource_comment" => {
                s.add(
                    "private.resource_comment_revisions",
                    format!("x.comment_id='{id}'::uuid"),
                );
            }
            _ => {}
        }
        let mut i = 0;
        while i < s.0.len() {
            let (t, p) = s.0[i].clone();
            i += 1;
            for fk in c.references(&t) {
                if !fk.cascade
                    || !edges::OWNED.contains(&format!("{}->{t}", fk.child).as_str())
                    || s.selector(&fk.child).is_some()
                {
                    continue;
                }
                let alias = format!("parent{i}");
                s.add(
                    &fk.child,
                    format!(
                        "exists(select 1 from {t} {alias} where ({}) and {})",
                        p.replace("x.", &format!("{alias}.")),
                        fk.join(&alias)
                    ),
                );
            }
        }
        if kind == "chat_room" {
            let by_room = format!("x.room_id='{id}'::uuid");
            let m = format!("in(select id from public.messages where room_id='{id}'::uuid)");
            s.add("private.chat_hidden_messages", format!("x.message_id {m}"));
            s.add("private.participant_chat_origins", &by_room);
            s.add(
                "private.chat_message_replies",
                format!("x.message_id {m} or x.reply_to_id {m}"),
            );
            s.add("private.chat_reply_requests", format!("x.reply_id {m}"));
            s.add("private.chat_topic_invitations", &by_room);
            s.add(
                "private.chat_topic_message_pins",
                format!("x.message_id {m}"),
            );
            s.add("public.course_chat_activity", by_room);
        }
        if let Some(p) = s.selector("public.course_runs") {
            s.add(
                "private.course_submission_settings",
                format!("x.run_id in (select x.id from public.course_runs x where {p})"),
            );
            s.add(
                "private.course_evaluations",
                format!("x.run_id='{id}'::uuid"),
            );
            s.add("private.course_evaluation_revisions",format!("x.evaluation_id in (select id from private.course_evaluations where run_id='{id}'::uuid)"));
            let pred = s.from("public.course_runs", "run_id").ok_or(INVALID)?;
            s.add("private.course_timed_exams", &pred);
            s.add("private.course_exam_results", pred);
        }
        if let Some(v) = s.from("public.document_versions", "submitted_version_id") {
            s.add("private.course_exam_results", v);
        }
        if let Some(j) = s.from("public.jobs", "job_id") {
            s.add("private.job_dispatch", j);
        }
        Ok(s)
    }
    async fn submission_versions(
        db: &mut PgConnection,
        docs: &[String],
    ) -> Result<BTreeMap<String, Vec<String>>> {
        let mut groups = BTreeMap::<String, Vec<String>>::new();
        if docs.is_empty() {
            return Ok(groups);
        }
        // Keep the independent per-document limit while fetching all submission keys together.
        let mut rows = sqlx::query_as::<_, (String, String)>(
            "select v.document_id::text, s.version_id::text
             from private.course_submissions s join public.document_versions v on v.id=s.version_id
             where v.document_id=any($1::text[]::uuid[])",
        )
        .bind(docs)
        .fetch(db);
        while let Some(row) = std::future::poll_fn(|cx| rows.as_mut().poll_next(cx)).await {
            let (document, version) = row?;
            let versions = groups.entry(uuid(&document)?).or_default();
            if versions.len() >= LIMIT {
                return Err(ReadError::TooLarge);
            }
            versions.push(uuid(&version)?);
        }
        Ok(groups)
    }
    fn child(c: &Catalog, kind: &str, id: &str, mut versions: Vec<String>) -> Result<Self> {
        let mut s = Self::base(c, kind, id)?;
        if kind == "document" {
            versions.sort_unstable();
            if !versions.is_empty() {
                let pos =
                    s.0.iter()
                        .position(|(t, _)| t == "private.course_exam_results")
                        .ok_or(INVALID)?;
                s.0.insert(
                    pos,
                    (
                        "private.course_submissions".into(),
                        format!("x.version_id in ('{}')", versions.join("','")),
                    ),
                );
            }
        }
        Ok(s)
    }
    pub(super) fn academic(&mut self) {
        let mut filters = Vec::new();
        if let Some(course) = self.selector("public.course_runs") {
            if let Some(run) = self.from("public.course_runs", "run_id") {
                self.add("private.course_assignments", run)
            }
            let pred=format!("x.assignment_id in (select assignment.id from private.course_assignments assignment
      join public.course_runs scoped on scoped.id = assignment.run_id where {})",course.replace("x.","scoped."));
            self.add("private.course_assignment_definitions", &pred);
            self.add("private.course_assignment_extensions", &pred);
            filters.push(pred);
        }
        if let Some(v) = self.from("public.document_versions", "file_version_id") {
            filters.push(v)
        }
        if !filters.is_empty() {
            let pred = filters.join(" or ");
            self.add("private.course_assignment_attempts", &pred);
            let attempts = format!(
                "in (select attempt.id from private.course_assignment_attempts attempt where {})",
                pred.replace("x.", "attempt.")
            );
            self.add(
                "private.course_assignment_reviews",
                format!("x.attempt_id {attempts}"),
            );
            self.add(
                "public.notifications",
                format!("x.kind = 'course_assignment_feedback' and x.resource_id {attempts}"),
            );
        }
        if let Some(run) = self.from("public.course_runs", "run_id") {
            for t in [
                "private.course_exam_time_revisions",
                "private.course_completion_policies",
                "private.course_completion_verifications",
            ] {
                self.add(t, &run);
            }
        }
    }
    pub(super) fn drafts(&mut self) {
        let filters = [
            ("public.course_runs", "course_run_id"),
            ("public.jobs", "job_id"),
        ]
        .into_iter()
        .filter_map(|(t, k)| {
            self.selector(t)
                .map(|p| format!("x.{k} in (select x.id from {t} x where {p})"))
        })
        .collect::<Vec<_>>();
        if !filters.is_empty() {
            self.add(
                "private.training_offer_creator_drafts",
                filters.join(" or "),
            );
        }
    }
    pub(super) fn receipts(&mut self) {
        let filters = [
            ("public.notifications", "notification_id"),
            ("public.organisations", "organisation_id"),
            ("private.client_course_requests", "request_id"),
            ("public.job_claims", "claim_id"),
        ]
        .into_iter()
        .filter_map(|(t, k)| {
            self.selector(t).map(|p| {
                format!(
                    "receipt.{k} in (select receipt_origin.id from {t} receipt_origin where {})",
                    p.replace("x.", "receipt_origin.")
                )
            })
        })
        .collect::<Vec<_>>();
        if filters.is_empty() {
            return;
        }
        let receipts = format!(
            "(select receipt.notification_id from private.customer_order_receipts receipt where {})",
            filters.join(" or ")
        );
        self.add("public.notifications", format!("x.id in {receipts}"));
        for t in [
            "private.notification_email_outbox",
            "private.customer_order_receipts",
        ] {
            self.add(t, format!("x.notification_id in {receipts}"));
        }
        self.merge();
    }
}
mod edges;
mod relations;
async fn ids(db: &mut PgConnection, sql: &'static str, id: &str) -> Result<Vec<String>> {
    checked(
        sqlx::query_scalar::<_, String>(sql)
            .bind(id)
            .fetch_all(db)
            .await?,
    )?
    .iter()
    .map(|s| uuid(s))
    .collect()
}
fn array(ids: &[String]) -> String {
    format!("'{{{}}}'::uuid[]", ids.join(","))
}

// Each UNION arm returns a group index and at most LIMIT + 1 UUIDs.
// An overflowing arm invalidates the entire plan. Canonical UUID text sorts
// in the same order as PostgreSQL UUID bytes, independent of DB collation.
struct KeyGroups<const N: usize>([Vec<String>; N]);
impl<const N: usize> KeyGroups<N> {
    fn new() -> Self {
        Self(std::array::from_fn(|_| Vec::new()))
    }
    fn push(&mut self, (group, raw): (i32, String)) -> Result<()> {
        let ids = self.0.get_mut(group as usize).ok_or(INVALID)?;
        if ids.len() >= LIMIT {
            return Err(ReadError::TooLarge);
        }
        ids.push(uuid(&raw)?);
        Ok(())
    }
    fn sorted(mut self) -> [Vec<String>; N] {
        for ids in &mut self.0 {
            ids.sort_unstable();
        }
        self.0
    }
}
