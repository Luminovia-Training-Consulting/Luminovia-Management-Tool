use super::*;

// This list pins both sides of each ownership join. A new constraint is a
// blocker until reviewed. Entries are comparisons only, never executable SQL.
const EDGES: &str = include_str!("edges.txt");

fn commercial(s: &mut Scope, id: &str) {
    // One source establishes ownership. Every other source must agree.
    let jobs = format!(
        r#"exists(select from (
 select r.organisation_id from public.course_runs r where r.id=x.course_run_id
 union all select q.organisation_id from private.client_course_requests q where q.job_id=x.id
 union all select o.organisation_id from private.job_commission_offers o where o.job_id=x.id
 union all select l.organisation_id from private.claim_revenue_ledger l where l.job_id=x.id
 ) sources where sources.organisation_id='{id}'::uuid)
 and not exists(select from (
 select r.organisation_id from public.course_runs r where r.id=x.course_run_id
 union all select q.organisation_id from private.client_course_requests q where q.job_id=x.id
 union all select o.organisation_id from private.job_commission_offers o where o.job_id=x.id
 union all select l.organisation_id from private.claim_revenue_ledger l where l.job_id=x.id
 ) other where other.organisation_id<>'{id}'::uuid)"#
    );
    s.add("public.jobs", &jobs);
    let owned = jobs.replace("x.", "j.");
    let agreements=format!("exists(select from public.job_claims c join public.jobs j on j.id=c.job_id where c.contract_id=x.id and ({owned}))
 and not exists(select from public.job_claims c join public.jobs j on j.id=c.job_id where c.contract_id=x.id and ({owned}) is not true)");
    let invoices=format!("exists(select from public.invoice_items it join public.job_claims c on c.id=it.claim_id join public.jobs j on j.id=c.job_id where it.invoice_id=x.id and ({owned}))
 and not exists(select from public.invoice_items it left join public.job_claims c on c.id=it.claim_id left join public.jobs j on j.id=c.job_id where it.invoice_id=x.id and ({owned}) is not true)");
    s.add("public.contracts", &agreements);
    s.add("public.invoices", &invoices);
    s.add("public.documents",format!("exists(select from public.document_versions v join public.contracts agreement on agreement.document_version_id=v.id where v.document_id=x.id and ({}))
 or exists(select from public.document_versions v join public.invoices invoice on invoice.document_version_id=v.id where v.document_id=x.id and ({}))",
 agreements.replace("x.","agreement."),invoices.replace("x.","invoice.")));
}

async fn immutable(db: &mut PgConnection) -> Result<BTreeSet<String>> {
    // Do not infer ownership of evidence or immutable accounting history
    // even if new guards have been added to an otherwise familiar table.
    // Also reject newly introduced non-numeric, non-UUID keys. Token,
    // nonce and assertion material must never become snapshot selectors.
    let tables=checked(sqlx::query_scalar::<_,String>("select t.tgrelid::regclass::text
 from pg_catalog.pg_trigger t join pg_catalog.pg_proc f on f.oid=t.tgfoid
 where t.tgenabled in('O','A') and (t.tgtype & 11)=11 and f.pronamespace='private'::regnamespace
 and f.proname in('immutable_delivery_evidence','immutable_assignment_amendment','immutable_accounting_record')
 union all
 select c.conrelid::regclass::text from pg_catalog.pg_constraint c
 join pg_catalog.pg_attribute a on a.attrelid=c.conrelid and a.attnum=any(c.conkey)
 where c.contype='p' and c.connamespace in ('public'::regnamespace,'private'::regnamespace)
 and a.atttypid not in ('uuid'::regtype,'smallint'::regtype,'integer'::regtype,'bigint'::regtype)
 limit 50001")
 .fetch_all(db).await?)?;
    Ok(tables.into_iter().collect())
}

async fn owned(
    db: &mut PgConnection,
    c: &Catalog,
    s: &mut Scope,
    id: &str,
    protected: &BTreeSet<String>,
) -> Result<()> {
    let edges = EDGES.lines().collect::<BTreeSet<_>>();
    let mut visited = BTreeSet::new();
    let mut i = 0;
    while i < s.0.len() {
        let table = s.0[i].0.clone();
        i += 1;
        if !visited.insert(table.clone()) {
            continue;
        }
        catalog::table(&table)?;
        if protected.contains(&table) {
            return Err(CHANGED);
        }
        // Materialize each parent to its actual keys before visiting dependents.
        // This keeps long or cyclic paths from expanding into nested SQL trees.
        let mut parent = Scope::default();
        let selector = s.selector(&table).ok_or(INVALID)?;
        if selector.len() > BYTES {
            return Err(ReadError::TooLarge);
        }
        parent.add(&table, selector);
        c.freeze(db, &mut parent).await?;
        let Some(p) = parent.selector(&table) else {
            continue;
        };
        let mut children = c.references(&table).collect::<Vec<_>>();
        children.sort_by(|a, b| a.child.cmp(&b.child));
        for fk in children {
            let child = &fk.child;
            let join = fk.join("p");
            if !edges.contains(format!("{table} {child} {join}").as_str())
                || protected.contains(child)
            {
                continue;
            }
            // Don't let an indirect link turn a shared accounting record, another
            // company's template/run, or a learner upload into a deletion target.
            if matches!(
                child.as_str(),
                "public.jobs"
                    | "public.invoices"
                    | "public.contracts"
                    | "private.course_submissions"
            ) {
                continue;
            }
            catalog::table(child)?;
            let mut pred = format!(
                "exists(select from {table} p where ({}) and {join})",
                p.replace("x.", "p.")
            );
            if child == "private.organisation_contract_files" {
                pred.push_str(" and x.retained_at is null");
            }
            if table != "public.organisations"
                && let Some(owner) = c
                    .references("public.organisations")
                    .find(|k| k.child == *child)
            {
                pred.push_str(&format!(" and exists(select from public.organisations owner where owner.id='{id}'::uuid and {})",owner.join("owner")));
            }
            s.add(child, pred);
        }
    }
    c.freeze(db, s).await?;
    Ok(())
}

pub(super) async fn build(
    db: &mut PgConnection,
    c: &Catalog,
    actor: &Actor,
    id: &str,
) -> Result<Scope> {
    let mut s = Scope::base(c, "organisation", id)?;
    commercial(&mut s, id);
    let protected = immutable(db).await?;
    owned(db, c, &mut s, id, &protected).await?;
    if s.selector("public.organisations").is_none() {
        return Err(CHANGED);
    }
    if s.selector("public.invoices").is_some() && !actor.has("finance.manage") {
        return Err(DENIED);
    }

    // The course alone does not own submissions. Only versions already
    // present in the frozen scope establish ownership of a learner's upload.
    if let Some(pred) = s.from("public.document_versions", "version_id") {
        s.add("private.course_submissions", pred);
    }
    if let Some(pred) = s.from("public.document_versions", "submitted_version_id") {
        s.add("private.course_exam_results", pred);
    }
    if let Some(pred) = s.from("public.course_runs", "run_id") {
        for table in [
            "private.course_submission_settings",
            "private.course_timed_exams",
            "private.course_exam_results",
            "private.training_control_escalations",
        ] {
            s.add(table, &pred);
        }
    }
    if let Some(pred) = s.from("public.jobs", "job_id") {
        s.add("private.job_dispatch", pred)
    }
    for table in [
        "private.company_dispatch_settings",
        "private.company_class_notes",
        "private.academy_customer_settings",
        "private.training_commercial_presets",
        "private.training_operational_presets",
    ] {
        s.add(table, format!("x.organisation_id='{id}'::uuid"));
    }
    let files = format!(
        "from private.organisation_contract_files f where f.organisation_id='{id}'::uuid and f.retained_at is null"
    );
    s.add(
        "public.documents",
        format!("x.id in(select f.document_id {files})"),
    );
    s.add(
        "public.document_versions",
        format!("x.id in(select f.version_id {files})"),
    );
    s.add(
        "private.organisation_contract_files",
        format!("x.organisation_id='{id}'::uuid and x.retained_at is null"),
    );
    s.merge();
    s.academic();
    s.drafts();
    s.receipts();
    if s.0.iter().any(|(t, _)| protected.contains(t)) {
        return Err(CHANGED);
    }
    c.freeze(db, &mut s).await?;
    Ok(s)
}
