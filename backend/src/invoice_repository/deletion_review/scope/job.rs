use super::*;
pub(super) async fn children(
    db: &mut PgConnection,
    c: &Catalog,
    s: &mut Scope,
    jobs: &[String],
    claims: &[String],
    rooms: &[String],
    admin_job: bool,
) -> Result<()> {
    let docs = links_dao::documents(db, jobs, rooms).await?;
    let comments = checked(
        crate::invoice_repository::projection_dao::resource_comments_for_many_job_id(&jobs)
            .scalar_all::<String>(&mut *db)
            .await?,
    )?;
    let mut versions = Scope::submission_versions(db, &docs).await?;
    for (kind, items) in [
        ("assignment", claims),
        ("chat_room", rooms),
        ("document", &docs),
        ("resource_comment", &comments),
    ] {
        for id in items {
            let keys = if kind == "document" {
                versions.remove(id).unwrap_or_default()
            } else {
                Vec::new()
            };
            let mut part = Scope::child(c, kind, id, keys)?;
            if admin_job {
                part.academic();
                part.0.retain(|(t, _)| {
                    !matches!(
                        t.as_str(),
                        "public.notifications"
                            | "private.notification_email_outbox"
                            | "private.notification_push_outbox"
                            | "public.profile_avatars"
                    )
                });
            }
            s.0.extend(part.0);
            if s.0.len() > LIMIT {
                return Err(ReadError::TooLarge);
            }
        }
    }
    Ok(())
}
fn notify(s: &mut Scope, p: &str) {
    s.add("public.notifications", p);
    for t in [
        "private.notification_email_outbox",
        "private.notification_push_outbox",
    ] {
        s.add(
            t,
            format!(
                "x.notification_id in(select notice.id from public.notifications notice where {})",
                p.replace("x.", "notice.")
            ),
        );
    }
}
pub(super) async fn run(db: &mut PgConnection, c: &Catalog, a: &Actor, id: &str) -> Result<Scope> {
    let id = uuid(id)?;
    let mut s = Scope::base(c, "job", &id)?;
    let by_job = format!("x.job_id='{id}'::uuid");
    s.add("private.course_offer_mail_publications", &by_job);
    let mut notice = format!("x.kind='course_offer_published' and x.resource_id='{id}'::uuid");
    let mut claims = vec![];
    if a.admin {
        claims = links_dao::claims(db, &id).await?;
        let rooms = links_dao::rooms(db, &id).await?;
        children(
            db,
            c,
            &mut s,
            std::slice::from_ref(&id),
            &claims,
            &rooms,
            true,
        )
        .await?;
        let [sessions, messages, w, subs, repl] =
            links_dao::job_links(db, &id, &claims, &rooms).await?;
        let sessions = array(&sessions);
        let messages = array(&messages);
        let w = array(&w);
        let subs = array(&subs);
        let repl = array(&repl);
        let cl = array(&claims);
        s.add(
            "private.claim_revenue_ledger",
            format!("{by_job} and x.claim_id=any({cl})"),
        );
        s.add(
            "private.company_lecturer_decisions",
            format!("x.claim_id=any({cl})"),
        );
        s.add("private.emergency_assignment_days", &by_job);
        s.add("private.assignment_withdrawals", format!("x.id=any({w})"));
        s.add(
            "private.assignment_withdrawal_commands",
            format!("x.withdrawal_id=any({w})"),
        );
        s.add("private.job_substitutions", format!("x.id=any({subs})"));
        s.add("private.replacement_offers", format!("x.id=any({repl})"));
        let r = repl.replace("::uuid[]", "::text[]");
        s.add(
            "private.replacement_requests",
            format!("x.result->>'id'=any({r}) or x.payload->>'offer'=any({r})"),
        );
        notice+=&format!(" or (x.kind='chat_message' and x.resource_id=any({messages}))
        or (x.kind in ('claim_confirmed', 'claim_cancelled') and x.resource_id=any({cl}))
        or (x.kind='session_reminder' and x.resource_id=any({sessions}))
        or (x.kind in ('assignment_withdrawal_requested', 'assignment_withdrawal_withdrawn', 'assignment_withdrawal_approved', 'assignment_withdrawal_rejected')
          and x.resource_id=any({w}))
        or (x.kind in ('substitution_proposed', 'substitution_closed') and x.resource_id=any({subs}))
        or (x.kind in ('replacement_available', 'replacement_completed') and x.resource_id=any({repl}))");
    }
    notify(&mut s, &notice);
    s.merge();
    s.drafts();
    if a.admin {
        let select = format!(" in(select id from public.job_claims where job_id='{id}'::uuid)");
        s.add(
            "private.assignment_removal_appeals",
            format!("x.claim_id{select}"),
        );
        let n = format!("kind='course_assignment_removal_appeal' and resource_id{select}");
        s.add("public.notifications", &n);
        for t in [
            "private.notification_email_outbox",
            "private.notification_push_outbox",
        ] {
            s.add(
                t,
                format!("x.notification_id in(select id from public.notifications where {n})"),
            );
        }
    }
    for t in [
        "private.job_matching_requirements",
        "private.job_publication_plans",
        "private.job_publication_invitees",
        "private.job_publication_requests",
        "private.training_offer_creator_drafts",
    ] {
        s.add(t, &by_job);
    }
    if a.admin {
        let cl = array(&claims);
        s.add(
            "private.training_assignment_delivery",
            format!("x.claim_id=any({cl})"),
        );
        s.add(
            "private.partial_teaching_replacements",
            format!("x.source_claim_id=any({cl}) and x.replacement_claim_id=any({cl})"),
        );
        if a.has("finance.manage") {
            invoices(db, &mut s, &claims).await?;
        }
    }
    s.merge();
    s.receipts();
    Ok(s)
}

async fn invoices(db: &mut PgConnection, s: &mut Scope, claims: &[String]) -> Result<()> {
    if claims.is_empty() {
        return Ok(());
    }
    // Read only references for invoices touching this deletion. Retain one
    // snapshot for all blockers and apply the bound to eligible IDs only.
    let mut candidates = links_dao::invoice_candidates(db, claims);
    let mut invoices = Vec::new();
    while let Some(row) = std::future::poll_fn(|cx| candidates.as_mut().poll_next(cx)).await {
        let row = row?;
        let flag = |name: &str| row.try_get::<bool, _>(name);
        if row.try_get::<Option<&str>, _>("status")? != Some("submitted")
            || flag("reviewed")?
            || flag("reviewer")?
            || flag("series")?
            || flag("outside_scope")?
            || flag("paid")?
            || flag("audited")?
        {
            continue;
        }
        if invoices.len() == LIMIT {
            return Err(ReadError::TooLarge);
        }
        invoices.push(uuid(row.try_get("id")?)?);
    }
    drop(candidates);
    invoices.sort_unstable();
    if invoices.is_empty() {
        return Ok(());
    }
    let docs = links_dao::invoice_docs(db, &invoices).await?;
    let inv = array(&invoices);
    s.add("public.invoices", format!("x.id=any({inv})"));
    s.add("public.invoice_items", format!("x.invoice_id=any({inv})"));
    s.add("public.documents", format!("x.id=any({})", array(&docs)));
    for t in ["public.document_versions", "private.document_organisation"] {
        s.add(t, format!("x.document_id=any({})", array(&docs)));
    }
    notify(
        s,
        &format!("x.kind='invoice_submitted' and x.resource_id=any({inv})"),
    );
    Ok(())
}
