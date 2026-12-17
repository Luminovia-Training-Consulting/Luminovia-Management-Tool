//! Offline migration of journal producers. Companion projections can return
//! source facts only inside their signed mutation. Legacy and nested writes
//! retain their original triggers, including the upload transition predicate.
#[path = "../../invoice_repository/oversight/actions.rs"]
mod actions;
use super::{
    audit_producers::{self, Hook},
    commands::Definition,
};
use crate::commands::{distinct, filtered_member, member, uid};
use luminovia_backend::invoice_repository::audit_signatures as audits;
use sea_query::{
    Expr, ExprTrait, Func, JoinType::InnerJoin, PostgresQueryBuilder, Query, QueryBuilder,
    extension::postgres::PgBinOper,
};
use std::io::{self, Write};

fn session(login: &str) -> Expr {
    Expr::custom_keyword("SESSION_USER")
        .eq(Expr::val(login.to_owned()).cast_as("name"))
        .and(Expr::custom_keyword("CURRENT_USER").eq("authenticated"))
}
fn authorized<'a>(identity: Expr, pins: &[&str], queries: impl Iterator<Item = &'a str>) -> Expr {
    identity
        .and(Expr::from(Func::cust("pg_catalog.pg_trigger_depth")).eq(0))
        .and(audit_producers::command_filter(pins, queries))
}
fn guard_text(condition: &Expr) -> String {
    let mut text = String::new();
    PostgresQueryBuilder.prepare_expr(condition, &mut text);
    text
}
fn activity<const N: usize>(columns: [&'static str; N], guard: Expr, restriction: Expr) -> String {
    Query::select()
        .columns(columns)
        .from(("private", "administration_activity"))
        .and_where(guard)
        .and_where(restriction)
        .to_string(PostgresQueryBuilder)
}

// Exact prior writer statements, expanded from 6600892.
const PRIOR_ISSUE: &str = "df9fd3c800570a235837ff808db97373fe30e1659714966078fde58f06cbb644";
const PRIOR_REVOKE: &str = "71c8af82e639d72d836893bfef973aeeef7c306f886a1a2de697ea900232e8da";
const PRIOR_ENQUIRY: &str = "6f3f0705027d390e9c836f8a9e68609a1154dac6e4e8f4438f4fa8c8ba41ac77";
const PRIOR_FILE: &str = "90f3ce768c79dc683b10c745535834429c2538339a69f33a444e39f5eb61ed91";
const PRIOR_LEARNING: &str = "9c531884a7decadd292a54d166037f4afbba1b4a26441652dbe08b9c83537af1";
const PRIOR_BILLING: &str = "5e931707d42de4b10c416758310aec6d753e90496c661f80cda8331d33b3a068";

/// Bind the trigger and write to the same identity and statement test.
fn gate<'a>(
    login: &str,
    role: &str,
    pins: &[&'static str],
    queries: impl Iterator<Item = &'a str>,
) -> String {
    let signed = audit_producers::signature_with_pins(pins, queries);
    format!(
        "({login}) and current_user='{role}'::name and pg_trigger_depth()=0
 and {signed}"
    )
}

/// Preserve the original insert-only interface. The sibling can use RETURNING
/// for generated IDs and timestamps only inside the approved
/// SQL. Reinstalling in reader-only mode also disables the sibling.
pub(super) fn source(
    out: &mut impl Write,
    login: &str,
    permission: &str,
    name: &str,
    (_, fields, table, restriction, grants): Definition<&str>,
    enabled: bool,
) -> io::Result<()> {
    let mut statements = audits()
        .filter_map(|(view, query)| (view == name).then_some(query))
        .peekable();
    if statements.peek().is_none() {
        return Ok(());
    }
    let expected = format!("insert({fields})");
    if !matches!(table, "public.audit_events" | "public.audit_events a")
        || (grants != "insert" && grants != expected)
    {
        return Err(io::Error::other("unexpected audit source privileges"));
    }
    let signed = gate(login, "authenticated", &[], statements);
    writeln!(
        out,
        "create or replace view private.journal_{name} with (security_barrier=true) as
 select id,actor_id,action,resource_id,details,created_at from {table}
 where {signed} and ({permission}) and ({restriction}) with local check option;
 revoke all on private.journal_{name} from public,anon,authenticated,service_role;"
    )?;
    if enabled {
        writeln!(
            out,
            "revoke select(details) on private.journal_{name} from authenticated;
 grant {expected},select(id,actor_id,action,resource_id,created_at)
 on private.journal_{name} to authenticated;"
        )?;
    }
    Ok(())
}

/// The same Rust catalogue drives dashboard filters and writes. Permissions
/// granted for limited reading cannot alter the set of facts recorded.
pub(super) fn commands(out: &mut impl Write, login: &str) -> io::Result<()> {
    let writer = session(login);
    let signed = authorized(writer.clone(), &[], audits().map(|(_, q)| q));
    // The scoped publisher has no JWT and must resolve an active administrator.
    let publisher = authorized(
        writer.clone(),
        &[],
        audits().filter_map(|(name, q)| (name == "pwa_publish_audit").then_some(q)),
    );
    let labels = Query::select()
        .expr_as(
            Func::cust("pg_catalog.unnest")
                .arg(Expr::val(actions::allowed(true)).cast_as("text[]")),
            "action",
        )
        .and_where(writer)
        .to_string(PostgresQueryBuilder);
    let fields = Expr::col("changed_fields");
    let branding = Expr::col("action").eq("academy.white_label.changed").and(
        fields.clone().binary(
            PgBinOper::Contained,
            Expr::val("{name,short_name,theme_color,support_url,privacy_url,legal_url,terms_url}")
                .cast_as("text[]"),
        ),
    );
    let actor: Expr = Expr::case(publisher, member("actor_id", "pwa_publisher", "id"))
        .finally(Expr::col("actor_id").eq(uid()))
        .into();
    let event = activity(
        [
            "id",
            "actor_id",
            "action",
            "resource_id",
            "created_at",
            "changed_fields",
        ],
        signed,
        fields.is_null().or(branding).and(actor),
    );
    writeln!(out,"create or replace view private.journal_actions with (security_barrier=true) as
 {labels};
 revoke all on private.journal_actions from public,anon,authenticated,service_role;
 grant select on private.journal_actions to authenticated;
 create or replace view private.journal_event with (security_barrier=true) as
 {event} with local check option;
 revoke all on private.journal_event from public,anon,authenticated,service_role;
 grant insert(id,actor_id,action,resource_id,created_at,changed_fields) on private.journal_event to authenticated;")?;
    audit_producers::mark(out, "private.journal_event", login)?;
    audit_producers::install(out, login)?;

    let signed = authorized(
        session(login),
        &[PRIOR_ISSUE, PRIOR_REVOKE],
        luminovia_backend::invoice_repository::support_grant_signatures().into_iter(),
    );
    let rows = activity(
        ["actor_id", "action", "resource_id"],
        signed.clone(),
        Expr::col("actor_id")
            .eq(uid())
            .and(Expr::col("action").is_in(["academy.support.granted", "academy.support.revoked"]))
            .and(filtered_member(
                "resource_id",
                "academy_support_actor",
                "grant_id",
                Expr::col("local_admin"),
            )),
    );
    writeln!(
        out,
        "create or replace view private.journal_support with (security_barrier=true) as
 {rows} with local check option;
 revoke all on private.journal_support from public,anon,authenticated,service_role;
 grant insert(actor_id,action,resource_id) on private.journal_support to authenticated;"
    )?;
    Hook {
        table: "private.academy_support_grants",
        event: "INSERT OR UPDATE OF revoked_at",
        name: "capture_support_grant_activity",
        routine: "capture_support_grant_activity",
        digest: "88333567ff3f1b92d1421148cacaff4502921005b3935007b0c80b43a2300399",
        condition: "",
    }
    .install(out, login, &guard_text(&signed))
}

/// Called inside the entry worker's optional website installation block.
pub(super) fn enquiry(out: &mut impl Write, login: &str) -> io::Result<()> {
    let signed = authorized(
        crate::worker_login::worker_session(login),
        &[PRIOR_ENQUIRY],
        std::iter::once(
            luminovia_backend::invoice_repository::worker_receipts_dao::enquiry_signature(),
        ),
    );
    let scope = Query::select()
        .expr(1)
        .from(("private", "entry_worker_scope"))
        .and_where(Expr::col("operation").eq("receive_website_enquiry"))
        .and_where(Expr::col("edition").eq("internal"))
        .take();
    let rows = activity(
        ["action", "resource_id"],
        signed.clone(),
        Expr::col("actor_id")
            .is_null()
            .and(Expr::col("action").eq("enquiry.received"))
            .and(Expr::col("resource_id").is_not_null())
            .and(Expr::exists(scope)),
    );
    writeln!(
        out,
        "create or replace view private.journal_enquiry with (security_barrier=true) as
 {rows} with local check option;
 revoke all on private.journal_enquiry from public,anon,authenticated,service_role;
 grant insert(action,resource_id) on private.journal_enquiry to service_role;"
    )?;
    Hook {
        table: "private.website_enquiries",
        event: "INSERT",
        name: "admin_activity_received_enquiry",
        routine: "admin_activity_record_enquiry",
        digest: "dcf37992f935054844010b81864044de2bf96b452698e7e05b5523d251daaf2f",
        condition: "",
    }
    .install(out, login, &guard_text(&signed))
}

/// The CTE joins the pre-update snapshot only for a version returned by the
/// worker's guarded UPDATE. If a different scanner login is still deployed,
/// the origin is empty for it and the original hook remains responsible.
pub(super) fn upload(out: &mut impl Write, login: &str) -> io::Result<()> {
    let signed = authorized(
        crate::worker_login::worker_session(login),
        &[PRIOR_FILE, PRIOR_LEARNING, PRIOR_BILLING],
        std::iter::once(luminovia_backend::invoice_repository::scoped_worker_dao::scan_signature())
            .chain(luminovia_backend::invoice_repository::scoped_worker_dao::upload_signatures()),
    );
    let origin = Query::select()
        .columns(["id", "uploaded_by", "document_id"].map(|k| ("v", k)))
        .from_as(("public", "document_versions"), "v")
        .join_as(
            InnerJoin,
            ("public", "documents"),
            "d",
            Expr::col(("d", "id"))
                .equals(("v", "document_id"))
                .and(Expr::col(("d", "current_version_id")).equals(("v", "id"))),
        )
        .and_where(signed.clone())
        .and_where(distinct(Expr::col(("v", "status")), Expr::val("clean")))
        .and_where(Expr::col(("d", "deleted_at")).is_null())
        .and_where(Expr::col(("d", "scope")).is_in(["personal", "job_before", "job_after"]))
        .and_where(Expr::col(("d", "kind")).is_in([
            "material",
            "invoice",
            "participant_submission",
        ]))
        .to_string(PostgresQueryBuilder);
    let rows = activity(
        ["actor_id", "action", "resource_id"],
        signed.clone(),
        Expr::col("action")
            .eq("document.uploaded")
            .and(Expr::col("resource_id").is_not_null()),
    );
    writeln!(
        out,
        "create or replace view private.journal_upload_origin with (security_barrier=true) as
 {origin};
 revoke all on private.journal_upload_origin from public,anon,authenticated,service_role;
 grant select on private.journal_upload_origin to service_role;
 create or replace view private.journal_upload with (security_barrier=true) as
 {rows} with local check option;
 revoke all on private.journal_upload from public,anon,authenticated,service_role;
 grant insert(actor_id,action,resource_id) on private.journal_upload to service_role;"
    )?;
    Hook {
        table: "public.document_versions",
        event: "UPDATE OF status",
        name: "admin_activity_clean_upload",
        routine: "admin_activity_record_upload",
        digest: "03f5a230a9b0d247ba82b21a37987838e4ff1416047f1e3600d43c825b29b5be",
        condition: "(((old.status IS DISTINCT FROM new.status) AND (new.status = 'clean'::text) AND (new.sha256 ~ '^[0-9a-f]{64}$'::text) AND (new.scanner_version IS NOT NULL)))",
    }.install(out, login, &guard_text(&signed))
}

#[test]
fn historical_activity_pins_precede_current_statements_without_rehashing() {
    use sha2::{Digest, Sha256};
    let query = luminovia_backend::invoice_repository::scoped_worker_dao::scan_signature();
    let current = format!("{:x}", Sha256::digest(query.as_bytes()));
    let rendered = gate(
        "source_guard",
        "service_role",
        &[PRIOR_FILE, PRIOR_LEARNING, PRIOR_BILLING],
        std::iter::once(query),
    );
    assert_eq!(
        rendered,
        format!(
            "(source_guard) and current_user='service_role'::name and pg_trigger_depth()=0
 and encode(sha256(convert_to(current_query(),'UTF8')),'hex') in ('{PRIOR_FILE}','{PRIOR_LEARNING}','{PRIOR_BILLING}','{current}')"
        )
    );
}
