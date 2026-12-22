use super::*;
mod links_dao;
use authority::Actor;
use key_filter::Key;
use selector_dao::{academic, chat::Link as ChatLink};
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
        s.archives();
        if kind == "account" {
            s.merge();
        }
        removal::cleanup::Cleanup::include(db, &mut s).await?;
        if kind == "course_template" && removal::templates_only() {
            template_scope(&id, s.0.iter().map(|(t, p)| (t.as_str(), p.as_str())))?;
        }
        Ok(s)
    }
    pub(super) fn archives(&mut self) {
        use selector_dao::archive;
        let mut items = Vec::with_capacity(2);
        // Keep the historical table and selector order used by review hashes.
        let message = self.selector("public.messages").map(|rule| {
            let (draft, message) = archive::messages(&rule);
            self.add("private.chat_message_draft_imports", draft);
            message
        });
        if let Some(rule) = self.selector("public.chat_rooms") {
            let (room, archive) = archive::rooms(&rule);
            self.add("private.chat_archives", room);
            items.push(archive);
        }
        items.extend(message);
        if !items.is_empty() {
            self.add("private.chat_archive_messages", items.join(" or "));
        }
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
        s.add(table, Key::Id.one(&id));
        match kind {
            "document" => {
                s.add("public.document_versions", Key::Document.one(&id));
                s.add(
                    "public.profile_avatars",
                    selector_dao::document::avatar(&id),
                );
            }
            "assignment" => {
                s.add("public.assignment_sessions", Key::Claim.one(&id));
                s.add("public.claim_events", Key::Claim.one(&id));
                s.add(
                    "public.notifications",
                    selector_dao::claim_notice::fingerprint(&id),
                );
                s.add(
                    "private.job_lifecycle_requests",
                    selector_dao::request::Owner::Claim.fingerprint(&id),
                );
            }
            "job" => {
                s.add("public.notifications",format!("x.resource_id='{id}'::uuid and x.kind in('job_matching','job_reopened','job_waitlist_available')"));
                s.add("private.client_course_requests", Key::Job.one(&id));
                s.add("private.job_commission_offers", Key::Job.one(&id));
                s.add("private.course_run_job_requests", Key::Job.one(&id));
                s.add(
                    "private.job_lifecycle_requests",
                    selector_dao::request::Owner::Job.fingerprint(&id),
                );
            }
            "chat_room" => {
                s.add("public.chat_members", Key::Room.one(&id));
                s.add("public.messages", Key::Room.one(&id));
                for t in ["public.message_reactions", "public.chat_message_revisions"] {
                    s.add(t, ChatLink::Message.fingerprint(&id));
                }
            }
            "resource_comment" => {
                s.add("private.resource_comment_revisions", Key::Comment.one(&id));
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
                s.add(&fk.child, owned_predicate(&t, &p, &alias, &fk.join(&alias)));
            }
        }
        if kind == "chat_room" {
            let by_room = Key::Room.one(&id);
            let message = ChatLink::Message.fingerprint(&id);
            s.add("private.chat_hidden_messages", &message);
            s.add("private.participant_chat_origins", &by_room);
            s.add(
                "private.chat_message_replies",
                ChatLink::Reply.fingerprint(&id),
            );
            s.add(
                "private.chat_reply_requests",
                ChatLink::ReplyRequest.fingerprint(&id),
            );
            s.add("private.chat_topic_invitations", &by_room);
            s.add("private.chat_topic_message_pins", message);
            s.add("public.course_chat_activity", by_room);
        }
        if let Some(p) = s.selector("public.course_runs") {
            s.add(
                "private.course_submission_settings",
                academic::run_settings(&p),
            );
            s.add("private.course_evaluations", Key::Run.one(&id));
            s.add(
                "private.course_evaluation_revisions",
                selector_dao::course::Link::Evaluation.fingerprint(&id),
            );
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
        let mut rows = links_dao::versions(db, docs);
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
                        selector_dao::document::submissions(&versions),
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
            let pred = academic::assignment(&course);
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
            let (reviews, feedback) = academic::dependents(&pred);
            self.add("private.course_assignment_reviews", reviews);
            self.add("public.notifications", feedback);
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
        use selector_dao::delivery;
        let filters = delivery::Origin::ALL
            .into_iter()
            .filter_map(|origin| origin.fingerprint(self))
            .collect::<Vec<_>>();
        if filters.is_empty() {
            return;
        }
        let (notices, links) = delivery::receipt_filters(&filters);
        self.add("public.notifications", notices);
        for t in [
            "private.notification_email_outbox",
            "private.customer_order_receipts",
        ] {
            self.add(t, &links);
        }
        self.merge();
    }
}
fn owned_predicate(table: &str, predicate: &str, alias: &str, join: &str) -> String {
    format!(
        "exists(select 1 from {table} {alias} where ({}) and {join})",
        predicate.replace("x.", &format!("{alias}."))
    )
}

// A root restriction alone is insufficient if an ownership edge or cleanup
// rule grows. Only the template's own two direct, template-keyed associations
// are eligible. Other references remain outside the scope and block removal.
pub(super) fn template_scope<'a>(
    id: &str,
    mut entries: impl Iterator<Item = (&'a str, &'a str)>,
) -> Result<()> {
    let table = "public.course_templates";
    let key = Key::Id.one(&uuid(id)?);
    if entries.next() != Some((table, key.as_str())) {
        return Err(CHANGED);
    }
    let linked = owned_predicate(table, &key, "parent1", "x.template_id=parent1.id");
    let mut seen = BTreeSet::new();
    for (child, predicate) in entries {
        if !matches!(
            child,
            "public.course_template_topics" | "private.course_template_planning_budgets"
        ) || predicate != linked
            || !seen.insert(child)
        {
            return Err(CHANGED);
        }
    }
    Ok(())
}

mod edges {
    pub(super) const OWNED: &[&str] = &[
        "public.user_roles->public.profiles",
        "public.lecturer_topics->public.profiles",
        "public.profile_details->public.profiles",
        "public.profile_avatars->public.profiles",
        "public.job_sessions->public.jobs",
        "public.job_requirements->public.jobs",
        "public.organisation_private_details->public.organisations",
        "public.organisation_contacts->public.organisations",
        "public.course_template_topics->public.course_templates",
        "private.course_template_planning_budgets->public.course_templates",
        "public.wiki_revisions->public.wiki_pages",
        "public.forum_posts->public.forum_threads",
        "public.forum_post_revisions->public.forum_posts",
        "public.forum_subscriptions->public.forum_threads",
        "public.forum_reports->public.forum_posts",
        "private.notification_preferences->public.profiles",
        "private.welcome_progress->public.profiles",
        "private.chat_content_versions->public.messages",
        "private.chat_mention_versions->private.chat_content_versions",
        "private.chat_mention_requests->public.profiles",
        "private.document_organisation->public.profiles",
        "private.document_organisation->public.documents",
        "private.saved_job_views->public.profiles",
        "private.attention_preferences->public.profiles",
        "private.announcement_revisions->private.portal_announcements",
        "private.announcement_publications->private.announcement_revisions",
        "private.announcement_acknowledgements->public.profiles",
        "private.announcement_acknowledgements->private.announcement_revisions",
        "private.announcement_requests->public.profiles",
        "private.global_event_requests->public.profiles",
        "private.qualification_states->public.profiles",
        "private.qualification_evidence->public.profiles",
        "private.qualification_evidence->public.document_versions",
        "private.qualification_events->public.profiles",
        "private.qualification_events->private.qualification_evidence",
        "private.qualification_requests->public.profiles",
        "private.delivery_preferences->public.profiles",
        "private.dashboard_preferences->public.profiles",
        "private.staff_contact_visibility->public.profiles",
        "private.push_subscriptions->public.profiles",
        "private.calendar_subscriptions->public.profiles",
        "private.personal_favourites->public.profiles",
        "private.job_waitlist->public.profiles",
        "private.job_waitlist->public.jobs",
        "private.job_briefings->public.jobs",
        "private.job_briefing_requests->public.jobs",
        "private.job_briefing_requests->public.profiles",
        "private.course_notebooks->public.profiles",
        "private.course_resource_acknowledgements->public.profiles",
        "private.notification_email_outbox->public.notifications",
        "private.notification_push_outbox->public.notifications",
        "private.notification_push_outbox->private.push_subscriptions",
        "private.teaching_preparation->public.job_claims",
        "private.client_request_briefs->private.client_course_requests",
        "private.client_request_revisions->private.client_course_requests",
    ];
}
mod relations {
    use super::Key;
    use Link::{Direct, Session};

    #[derive(Clone, Copy)]
    pub(super) enum Link {
        Direct(Key),
        Session,
    }

    pub(super) const OWNED: &[(&str, Link)] = &[
        ("private.course_creator_drafts", Direct(Key::CourseRun)),
        ("private.academy_course_draft_requests", Direct(Key::Run)),
        ("private.course_class_assignments", Direct(Key::Course)),
        ("private.course_workspace_settings", Direct(Key::Run)),
        ("private.course_preparation_items", Direct(Key::Run)),
        ("private.academy_preparation_requests", Direct(Key::Course)),
        ("private.course_readiness_settings", Direct(Key::CourseRun)),
        ("private.course_readiness_tasks", Direct(Key::CourseRun)),
        (
            "private.course_instruction_receipts",
            Direct(Key::CourseRun),
        ),
        ("private.course_readiness_events", Direct(Key::CourseRun)),
        ("private.course_content_drafts", Direct(Key::CourseRun)),
        ("private.course_content_revisions", Direct(Key::CourseRun)),
        ("private.course_welcome_revisions", Direct(Key::CourseRun)),
        ("private.course_meeting_links", Direct(Key::CourseRun)),
        ("private.course_start_policies", Direct(Key::CourseRun)),
        ("private.course_start_alerts", Direct(Key::CourseRun)),
        ("private.course_closeout_reviews", Direct(Key::CourseRun)),
        ("private.course_prepared_days", Direct(Key::CourseRun)),
        ("private.course_exam_settings", Direct(Key::Run)),
        ("private.course_exam_preparation", Direct(Key::Run)),
        ("private.course_exam_documents", Direct(Key::Run)),
        ("private.course_teaching_outlines", Direct(Key::CourseRun)),
        ("private.course_access_preparation", Direct(Key::CourseRun)),
        (
            "private.training_control_acknowledgements",
            Direct(Key::Run),
        ),
        ("private.training_course_delivery", Direct(Key::CourseRun)),
        ("private.training_session_delivery", Session),
    ];
}
pub(super) fn array(ids: &[String]) -> String {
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
