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
    let docs = checked(
        sqlx::query_scalar::<_, String>(
            "select id::text from public.documents where
 (scope in ('job_before','job_after') and job_id=any($1::text[]::uuid[]) and room_id is null)
 or (scope='room' and room_id=any($2::text[]::uuid[]) and job_id is null) order by id limit 50001",
        )
        .bind(jobs)
        .bind(rooms)
        .fetch_all(&mut *db)
        .await?,
    )?;
    let comments=checked(sqlx::query_scalar::<_,String>("select id::text from private.resource_comments where job_id=any($1::text[]::uuid[]) order by id limit 50001").bind(jobs).fetch_all(&mut *db).await?)?;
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
        claims=ids(db,"select id::text from public.job_claims where job_id=$1::text::uuid order by id limit 50001",&id).await?;
        let rooms=ids(db,"select r.id::text from public.chat_rooms r join public.jobs j on j.id=r.job_id where j.id=$1::text::uuid and r.kind='lecturer_course' and (r.course_run_id is null or r.course_run_id=j.course_run_id) order by r.id limit 50001",&id).await?;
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
        let query = "(select 0 kind,id::text id from public.assignment_sessions where claim_id=any($1::text[]::uuid[]) limit 50001)
          union all (select 1,id::text from public.messages where room_id=any($2::text[]::uuid[]) limit 50001)
          union all (select 2,id::text from private.assignment_withdrawals where claim_id=any($1::text[]::uuid[]) limit 50001)
          union all (select 3,id::text from private.job_substitutions where job_id=$3::text::uuid and original_claim_id in(select id from public.job_claims where job_id=$3::text::uuid) and (accepted_claim_id is null or accepted_claim_id in(select id from public.job_claims where job_id=$3::text::uuid)) limit 50001)
          union all (select 4,id::text from private.replacement_offers where original_claim_id=any($1::text[]::uuid[]) and (replacement_claim_id is null or replacement_claim_id=any($1::text[]::uuid[])) limit 50001)
        ";
        let mut rows = sqlx::query_as::<_, (i32, String)>(query)
            .bind(&claims)
            .bind(&rooms)
            .bind(&id)
            .fetch(&mut *db);
        let mut groups = KeyGroups::<5>::new();
        while let Some(row) = std::future::poll_fn(|cx| rows.as_mut().poll_next(cx)).await {
            groups.push(row?)?;
        }
        drop(rows);
        let [sessions, messages, w, subs, repl] = groups.sorted();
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
async fn group(db: &mut PgConnection, sql: &'static str, keys: &[String]) -> Result<Vec<String>> {
    checked(
        sqlx::query_scalar::<_, String>(sql)
            .bind(keys)
            .fetch_all(db)
            .await?,
    )?
    .iter()
    .map(|s| uuid(s))
    .collect()
}
async fn invoices(db: &mut PgConnection, s: &mut Scope, claims: &[String]) -> Result<()> {
    if claims.is_empty() {
        return Ok(());
    }
    // Read only references for invoices touching this deletion. Retain one
    // snapshot for all blockers and apply the bound to eligible IDs only.
    let mut candidates = sqlx::query(
        "select i.id::text,i.status::text,i.reviewed_at is not null reviewed,
         i.reviewed_by is not null reviewer,i.series_approval_id is not null series,
         exists(select from public.invoice_items t where t.invoice_id=i.id
             and not(t.claim_id=any($1::text[]::uuid[]))) outside_scope,
         exists(select from public.payment_records p where p.invoice_id=i.id) paid,
         exists(select from public.audit_events a where a.resource_id=i.id
             and a.action='invoice.reviewed') audited
         from public.invoices i where exists(select from public.invoice_items t
             where t.invoice_id=i.id and t.claim_id=any($1::text[]::uuid[]))",
    )
    .bind(claims)
    .fetch(&mut *db);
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
    let docs=group(db,"select distinct d.id::text from public.invoices i join public.document_versions v on v.id=i.document_version_id join public.documents d on d.id=v.document_id
 where i.id=any($1::text[]::uuid[]) and d.scope='personal' and d.kind='invoice' and d.owner_id=i.user_id and d.job_id is null and d.room_id is null
 and not exists(select from public.document_versions v2 join public.invoices i2 on i2.document_version_id=v2.id where v2.document_id=d.id and not(i2.id=any($1::text[]::uuid[]))) order by 1 limit 50001",&invoices).await?;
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
