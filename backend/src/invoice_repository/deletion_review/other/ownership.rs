//! Only signed-off parent/child column pairs imply ownership. New foreign
//! keys and immutable records are inspected as references by snapshot::review.
//! The allowlist supplies comparisons only, never executable SQL fragments.
use super::*;
const EDGES: &str = include_str!("edges.txt");
async fn immutable(db: &mut PgConnection) -> Result<BTreeSet<String>> {
    let tables=checked(sqlx::query_scalar::<_,String>("select t.tgrelid::regclass::text from pg_catalog.pg_trigger t
 join pg_catalog.pg_proc f on f.oid=t.tgfoid where t.tgenabled in ('O','A') and (t.tgtype & 11)=11
 and f.pronamespace='private'::regnamespace and f.proname in ('immutable_delivery_evidence','immutable_assignment_amendment','immutable_accounting_record') limit 50001")
        .fetch_all(db).await?)?;
    Ok(tables.into_iter().collect())
}
async fn owned(
    db: &mut PgConnection,
    c: &Catalog,
    s: &mut Scope,
    protected: &BTreeSet<String>,
) -> Result<()> {
    let approved = EDGES.lines().collect::<BTreeSet<_>>();
    let mut seen = BTreeSet::new();
    let mut i = 0;
    while i < s.0.len() {
        let table = s.0[i].0.clone();
        i += 1;
        if !seen.insert(table.clone()) {
            continue;
        }
        catalog::table(&table)?;
        let mut children = c
            .references(&table)
            .filter(|fk| {
                !protected.contains(&fk.child)
                    && approved.contains(format!("{table} {} {}", fk.child, fk.join("p")).as_str())
            })
            .collect::<Vec<_>>();
        if children.is_empty() {
            continue;
        }
        let mut parent = Scope::default();
        let predicate = s.selector(&table).ok_or(INVALID)?;
        if predicate.len() > BYTES {
            return Err(ReadError::TooLarge);
        }
        parent.add(&table, predicate);
        c.freeze(db, &mut parent).await?;
        let Some(p) = parent.selector(&table) else {
            continue;
        };
        children.sort_by_key(|fk| &fk.child);
        for fk in children {
            catalog::table(&fk.child)?;
            let child = &fk.child;
            let join = fk.join("p");
            let parent = p.replace("x.", "p.");
            s.add(
                child,
                format!("exists(select from {table} p where ({parent}) and {join})"),
            );
        }
    }
    c.freeze(db, s).await?;
    if s.selector("public.profiles").is_none() {
        return Err(CHANGED);
    }
    Ok(())
}
pub(super) async fn build(db: &mut PgConnection, c: &Catalog, id: &str) -> Result<Scope> {
    let id = uuid(id)?;
    let mut s = Scope::default();
    s.add("public.profiles", format!("x.id='{id}'::uuid"));
    let protected = immutable(db).await?;
    owned(db, c, &mut s, &protected).await?;
    // These are explicit account dependencies, including non-cascading
    // references. An invitation is never a separately addressable target.
    for (table, col) in [
        ("private.company_class_notes", "author_id"),
        ("private.chat_reply_requests", "actor_id"),
        ("private.course_exam_results", "participant_id"),
        ("private.course_exam_time_revisions", "participant_id"),
        ("private.course_completion_verifications", "user_id"),
        ("private.training_course_copy_requests", "actor_id"),
        ("private.training_offer_creator_drafts", "owner_id"),
        ("private.platform_json_plan_receipts", "actor_id"),
        ("private.calendar_json_command_receipts", "actor_id"),
        ("private.course_catalogue_json_receipts", "actor_id"),
        ("private.job_direct_edit_receipts", "actor_id"),
        ("private.course_json_import_receipts", "actor_id"),
        ("private.chat_archives", "owner_id"),
    ] {
        s.add(table, format!("x.{col}='{id}'::uuid"));
    }
    for (table, a, b) in [
        ("private.chat_topic_invitations", "inviter_id", "invitee_id"),
        ("private.person_ratings", "author_id", "person_id"),
        ("private.course_evaluations", "user_id", "participant_id"),
    ] {
        s.add(table, format!("x.{a}='{id}'::uuid or x.{b}='{id}'::uuid"));
    }
    for (parent, child, key) in [
        (
            "private.course_evaluations",
            "private.course_evaluation_revisions",
            "evaluation_id",
        ),
        (
            "private.chat_archives",
            "private.chat_archive_messages",
            "archive_id",
        ),
        (
            "public.document_versions",
            "private.course_submissions",
            "version_id",
        ),
        (
            "public.document_versions",
            "private.course_exam_results",
            "submitted_version_id",
        ),
    ] {
        if let Some(pred) = s.from(parent, key) {
            s.add(child, pred);
        }
    }
    s.academic();
    if let Some(attempts) = s.from("private.course_assignment_attempts", "resource_id") {
        s.add(
            "public.notifications",
            format!("x.kind='course_assignment_feedback' and ({attempts})"),
        );
    }
    s.receipts();
    s.merge();
    if s.0.iter().any(|(t, _)| protected.contains(t)) {
        return Err(DENIED);
    }
    Ok(s)
}
