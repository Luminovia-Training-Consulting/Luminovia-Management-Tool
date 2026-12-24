//! Only commands compiled into this writer can supply a corresponding event.
//! An authenticated browser, another login, a nested trigger or a different
//! statement always takes the original trigger path.
use crate::trigger_verification::{Guard, Trigger};
pub(super) use luminovia_backend::invoice_repository::business_activity as sql;
use sea_query::{Condition, Expr, ExprTrait, Func, PostgresQueryBuilder, Query};
#[cfg(test)]
use sha2::{Digest, Sha256};
use sql::activity_fingerprint;
mod views_dao;
include!("business_activity_views.rs");
use std::io::{self, Write};

const CAPTURE: &str = "8adbaf14208f72bd3c14361cbe71bab8928ad7dff51eaeb2b80a0c8fc766a157";

pub(super) type Hook = (
    &'static str,
    &'static str,
    &'static str,
    &'static [&'static str],
);

fn submission_and_import_hooks() -> &'static [Hook] {
    use luminovia_backend::invoice_repository as repo;
    use std::sync::LazyLock;
    static SQL: LazyLock<[[&str; 1]; 5]> = LazyLock::new(|| {
        [
            [repo::import_offer_statement()],
            [repo::upload_submission_statement()],
            [repo::invoice_create_statement()],
            [repo::invoice_item_statement()],
            [repo::material_restore_statement()],
        ]
    });
    static HOOKS: LazyLock<[Hook; 6]> = LazyLock::new(|| {
        [
            ("private.client_course_requests", "id", "all", &SQL[0]),
            ("private.course_submissions", "run_id", "all", &SQL[1]),
            ("public.invoices", "id", "all", &SQL[2]),
            ("public.invoice_items", "invoice_id", "all", &SQL[3]),
            ("public.documents", "id", "job_material", &SQL[4]),
            (
                "public.course_enrolments",
                "course_run_id",
                "all",
                repo::registration_statements(),
            ),
        ]
    });
    &*HOOKS
}

fn hooks() -> impl Iterator<Item = &'static Hook> {
    use luminovia_backend::invoice_repository as repo;
    // Keep the iterator type independent of the number of writer groups.
    let groups = [
        submission_and_import_hooks(),
        repo::academy_write_hooks(),
        repo::academy_role_hooks(),
        repo::participant_membership_hooks(),
        repo::scoped_activity_hooks(),
        repo::catalogue_topic_hooks(),
        repo::enquiry_hooks(),
        repo::catalogue_hooks(),
        repo::accounting_hooks(),
        repo::readiness_business_hooks(),
        repo::workflow_hooks(),
        repo::plan_activity_hooks(),
        repo::recorded_hooks(),
        repo::exam_write_hooks(),
        repo::support_change_hooks(),
        repo::support_activity_hooks(),
        repo::announcement_activity_hooks(),
        repo::import_template_activity_hooks(),
        repo::intake_hooks(),
        repo::reservation_hooks(),
        repo::slot_write::job_slot_hooks(),
        repo::filled_job_activity_hooks(),
        repo::class_activity_hooks(),
        repo::creator_copy_hooks(),
        repo::company_activity_hooks(),
        repo::copy_template_hooks(),
        repo::course_slot_hooks(),
        repo::block_load_template_hooks(),
        repo::academy_manage_delegation_hooks(),
        repo::academy_customer_settings_hooks(),
        repo::settings_activity_hooks(),
        repo::forum_creation_hooks(),
        repo::metadata_activity_hooks(),
        repo::exam_activity_hooks(),
        repo::edit_template_activity_hooks(),
        repo::premium_create_hooks(),
        repo::profile_activity_hooks(),
        repo::account_hooks(),
        repo::clock_hooks(),
        repo::account_membership_hooks(),
        repo::submission_hooks(),
        repo::block_load_times_hooks(),
        repo::certificate_activity_hooks(),
        repo::wiki_activity_hooks(),
        repo::created_ws_edit_settings_hooks(),
        repo::path_program_create_hooks(),
        repo::forum_edit_hooks(),
        repo::premium_settings_hooks(),
        repo::cancellation_hooks(),
        repo::block_edit_template_hooks(),
        repo::updated_ws_edit_settings_hooks(),
        repo::announcement_archive_activity_hooks(),
        repo::submission_intake_hooks(),
        repo::invitation_edit_activity_hooks(),
        repo::calendar_hooks(),
        repo::swap_hooks(),
        repo::job_write_hooks(),
        repo::job_change_hooks(),
        repo::job_decision_hooks(),
        repo::job_revision_hooks(),
        repo::job_command_hooks(),
    ];
    groups.into_iter().flatten()
}

pub(super) fn statements_for(hooks: &[Hook], table: &str) -> io::Result<&'static [&'static str]> {
    hooks
        .iter()
        .find(|hook| hook.0 == table)
        .map(|hook| hook.3)
        .ok_or_else(|| io::Error::other(format!("missing activity statements for {table}")))
}

pub(super) fn statement_for(hooks: &[Hook], table: &str) -> io::Result<&'static str> {
    let [statement] = statements_for(hooks, table)? else {
        return Err(io::Error::other(format!(
            "missing single statement for {table}"
        )));
    };
    Ok(statement)
}

#[test]
fn registered_signatures_keep_original_table_scope_and_order() {
    // Snapshot of the fully expanded beacef5 writer commands, before pinning.
    let mut snapshot = Sha256::new();
    let mut count = 0;
    for &(table, key, filter, commands) in sql::REGISTERED.iter() {
        for &command in commands {
            snapshot.update(format!("{table}|{key}|{filter}|{command}\n"));
            count += 1;
        }
    }
    assert_eq!(count, 291);
    assert_eq!(
        luminovia_backend::hex::encode_lower(&snapshot.finalize()),
        "007fab8458feaa3819014c76e4fd149b187531dee5c037efc7e18a608e38f11d"
    );
}

pub(crate) fn trigger_pins() -> Vec<(String, String, String, String)> {
    let mut tables = std::collections::BTreeSet::new();
    for table in sql::REGISTERED
        .iter()
        .map(|h| h.0)
        .chain(hooks().map(|h| h.0))
    {
        tables.insert(table);
    }
    tables
        .into_iter()
        .map(|table| {
            (
                table.to_owned(),
                "capture_business_activity".to_owned(),
                "capture_business_activity".to_owned(),
                CAPTURE.to_owned(),
            )
        })
        .collect()
}

// Exact writer fingerprints from 5690dec. During a rolling update the previous
// API may still emit its own activity events after the installer has run.
pub(super) const PREVIOUS_STEP_INSERT: &str =
    "b8be7fbd42e137a4ebaed1519bd9cb9a7573d5227ec8c74cfeb88b6ac0a8446f";
fn prior_activity(table: &str) -> &'static [&'static str] {
    match table {
        "private.course_class_assignments" => {
            &["610c52cadebac74f0c0b8ed3bbab4ba7cc52ce027daa8721ed8e435715808b7e"]
        }
        "private.course_exam_settings" => {
            &["a850c791eb0f58f366f953a9d207fc6ddbe5bf2c5895e71bd4123f64c759bc9e"]
        }
        "private.learning_program_courses" => &[
            "06bf556f0e49e136b08adeb8f937e1cdcb475ef8ea6945624e604475ca0d2ef9",
            PREVIOUS_STEP_INSERT,
        ],
        "private.learning_program_members" => {
            &["18fdbf1293a54d3a73ab4138696aa7789672efc38136abc7289f0ec5cbabe6da"]
        }
        "private.learning_programs" => &[
            "b0c15d84753e46f6c48e50cc6fdacd43468f7eecbb3b6658da18249486f46ce4",
            "018085350f6d942dda9e99b0a084a4a3076c8f1dd8d9079712e6cbc8d904df17",
            "9483bbad2450a494342ea072f810668f92190ac7731a0c62883b422a940522cc",
            "5ba3224c5a884d0db7abc7adce99d6a20e3ff1c25a0b42c4306f87ce25e9fcfc",
        ],
        _ => &[],
    }
}

pub(super) fn install(out: &mut impl Write, login: &str) -> io::Result<()> {
    use sea_query::extension::postgres::PgExpr;
    let writer = Expr::custom_keyword("SESSION_USER")
        .eq(Expr::val(login).cast_as("name"))
        .and(Expr::custom_keyword("CURRENT_USER").eq(Expr::val("authenticated").cast_as("name")))
        .and(Expr::from(Func::cust("pg_catalog.pg_trigger_depth")).eq(0));
    let fingerprint =
        crate::trigger_catalogue::signature_hash(Func::cust("pg_catalog.current_query").into());
    let mut allowed = Condition::any();
    let mut by_table = std::collections::BTreeMap::new();
    // Keep each group's replacements after its original commands. The
    // generated trigger definition is sealed, so order is significant.
    for &(table, key, filter, commands) in sql::REGISTERED.iter().chain(hooks()) {
        let (original_key, original_filter, queries) =
            by_table.entry(table).or_insert((key, filter, Vec::new()));
        if *original_key != key || *original_filter != filter {
            return Err(io::Error::other("conflicting activity metadata"));
        }
        queries.extend_from_slice(commands);
        queries.extend(
            commands
                .iter()
                .filter_map(|s| luminovia_backend::invoice_repository::CourseWrite::replacement(s)),
        );
    }
    for (table, (key, filter, commands)) in by_table {
        let hashes = commands
            .iter()
            .map(|q| activity_fingerprint(q))
            .chain(prior_activity(table).iter().map(|hash| hash.to_string()));
        let matched = fingerprint.clone().is_in(hashes);
        let kind = table
            .split_once('.')
            .ok_or_else(|| io::Error::other("invalid activity table"))?
            .1;
        allowed = allowed.add(Expr::col("resource_kind").eq(kind).and(matched.clone()));
        let trigger = Trigger {
            table,
            name: "capture_business_activity",
            event: "AFTER INSERT OR DELETE OR UPDATE",
            function: "capture_business_activity",
            guard: Guard::Activity {
                digest: CAPTURE,
                key,
                filter,
            },
        };
        let verification = trigger.verify(login, "");
        let comment = trigger.comment(login);
        let mut bypass = String::new();
        sea_query::QueryBuilder::prepare_expr(
            &PostgresQueryBuilder,
            &writer.clone().and(matched),
            &mut bypass,
        );
        writeln!(
            out,
            r#"{verification};
create or replace trigger capture_business_activity after insert or delete or update on {table} for each row
 when (({bypass}) is not true)
 EXECUTE FUNCTION private.capture_business_activity('{key}', '{filter}');
{comment}
 \gexec"#
        )?;
    }
    let actions = [".created", ".deleted", ".updated"].map(|suffix| {
        Expr::val("activity.")
            .concatenate(Expr::col("resource_kind"))
            .concatenate(suffix)
    });
    let rows = Query::select()
        .columns(["actor_id", "action", "resource_id", "resource_kind"])
        .from(("private", "administration_activity"))
        .and_where(writer)
        .and_where(Expr::col("actor_id").eq(crate::commands::uid()))
        .and_where(Expr::col("action").is_in(actions))
        .cond_where(allowed)
        .to_string(PostgresQueryBuilder);
    writeln!(
        out,
        r#"create or replace view private.command_business_activity with(security_barrier=true) as
 {rows} with local check option;
revoke all on private.command_business_activity from public,anon,authenticated,service_role;
grant insert(actor_id,action,resource_id,resource_kind) on private.command_business_activity to authenticated;"#
    )
}

#[cfg(test)]
fn activity_rules(output: &str) -> impl Iterator<Item = &str> {
    output.split("\"resource_kind\" = ").skip(1)
}

#[test]
fn installer_accepts_previous_and_typed_support_message_statements() {
    let mut output = Vec::new();
    install(&mut output, "support_fixture_login").unwrap();
    let output = String::from_utf8(output).unwrap();
    let (_, key, filter, [current]) =
        luminovia_backend::invoice_repository::support_activity_hooks()
            .iter()
            .find(|hook| hook.0 == "private.support_messages")
            .expect("support message hook")
    else {
        panic!("one support message signature");
    };
    assert_eq!((*key, *filter), ("ticket_id", "all"));
    let previous = sql::CREATED_ASSIST_UPDATE_MESSAGES;
    let hashes = [previous, *current].map(|query| format!("'{}'", activity_fingerprint(query)));
    assert_ne!(hashes[0], hashes[1]);
    let gate = activity_rules(&output)
        .find(|line| line.starts_with("'support_messages' AND "))
        .unwrap();
    assert!(gate.contains(&format!(" IN ({}, {})", hashes[0], hashes[1])));
}

#[test]
fn installer_accepts_previous_and_typed_announcement_creates() {
    let mut output = Vec::new();
    install(&mut output, "announcement_fixture_login").unwrap();
    let output = String::from_utf8(output).unwrap();
    let table = "private.portal_announcements";
    let hooks = luminovia_backend::invoice_repository::announcement_activity_hooks();
    let (_, key, filter, _) = hooks.iter().find(|hook| hook.0 == table).unwrap();
    assert_eq!((*key, *filter), ("id", "all"));
    let current = statements_for(hooks, table).unwrap();
    assert_eq!(current.len(), 2);
    let allowed = activity_rules(&output)
        .find(|line| line.contains("'portal_announcements' AND"))
        .unwrap();
    for query in [
        sql::CREATED_ASSIST_EDIT_NOTICES,
        sql::UPDATED_ASSIST_EDIT_NOTICES,
    ]
    .into_iter()
    .chain(current.iter().copied())
    {
        assert!(allowed.contains(&format!("'{}'", activity_fingerprint(query))));
    }
}

#[test]
fn installer_accepts_previous_and_typed_import_creates() {
    let mut output = Vec::new();
    install(&mut output, "import_template_fixture_login").unwrap();
    let output = String::from_utf8(output).unwrap();
    let hooks = luminovia_backend::invoice_repository::import_template_activity_hooks();
    for (table, key, previous) in [
        (
            "public.course_templates",
            "id",
            sql::CREATED_IMPORT_TEMPLATES,
        ),
        ("public.course_sessions", "id", sql::CREATED_IMPORT_SESSIONS),
        ("public.jobs", "id", sql::CREATED_IMPORT_JOBS),
        (
            "private.course_exam_settings",
            "run_id",
            sql::CREATED_IMPORT_EXAMS,
        ),
    ] {
        let current = statement_for(hooks, table).unwrap();
        assert!(hooks.iter().any(|h| (h.0, h.1, h.2) == (table, key, "all")));
        let [previous, current] =
            [previous, current].map(|query| format!("'{}'", activity_fingerprint(query)));
        assert_ne!(previous, current);
        let kind = table.split_once('.').unwrap().1;
        let allowed = activity_rules(&output)
            .find(|line| line.contains(&format!("'{kind}' AND")))
            .unwrap();
        assert!(allowed.contains(&previous));
        assert!(allowed.contains(&current));
    }
}

#[test]
fn installer_accepts_previous_and_typed_import_job_updates() {
    let mut output = Vec::new();
    install(&mut output, "import_job_fixture_login").unwrap();
    let output = String::from_utf8(output).unwrap();
    let allowed = activity_rules(&output)
        .find(|line| line.contains("'jobs' AND"))
        .unwrap();
    let old = sql::REVIEWED_UPDATED_IMPORT_JOBS;
    let new = luminovia_backend::invoice_repository::filled_job_statement();
    assert_ne!(old, new);
    for command in [old, new] {
        assert!(allowed.contains(&format!("'{}'", activity_fingerprint(command))));
    }
}

#[test]
fn installer_accepts_previous_and_typed_support_ticket_commands() {
    let mut output = Vec::new();
    install(&mut output, "support_ticket_fixture_login").unwrap();
    let output = String::from_utf8(output).unwrap();
    let (_, key, filter, [create, update]) =
        luminovia_backend::invoice_repository::support_activity_hooks()
            .iter()
            .find(|hook| hook.0 == "private.support_tickets")
            .expect("support ticket hook")
    else {
        panic!("one support ticket signature per operation");
    };
    assert_eq!((*key, *filter), ("id", "all"));
    let allowed = activity_rules(&output)
        .find(|line| line.contains("'support_tickets' AND"))
        .unwrap();
    for (previous, current) in [
        (sql::CREATED_ASSIST_WRITE_TICKETS, *create),
        (sql::UPDATED_ASSIST_UPDATE_TICKET, *update),
    ] {
        assert_ne!(previous, current);
        for command in [previous, current] {
            assert!(allowed.contains(&format!("'{}'", activity_fingerprint(command))));
        }
    }
}

#[test]
fn installer_accepts_previous_and_typed_class_creates() {
    let mut output = Vec::new();
    install(&mut output, "class_fixture_login").unwrap();
    let output = String::from_utf8(output).unwrap();
    let table = "private.course_classes";
    let hooks = luminovia_backend::invoice_repository::class_activity_hooks();
    let current = statement_for(hooks, table).unwrap();
    let (_, key, filter, _) = hooks.iter().find(|hook| hook.0 == table).unwrap();
    assert_eq!((*key, *filter), ("id", "all"));
    let previous = sql::CREATED_CLASS_WRITE_CLASSES;
    assert_ne!(previous, current);
    let allowed = activity_rules(&output)
        .find(|line| line.contains("'course_classes' AND"))
        .unwrap();
    for command in [previous, current] {
        assert!(allowed.contains(&format!("'{}'", activity_fingerprint(command))));
    }
}

#[test]
fn installer_accepts_previous_and_typed_creator_template_copies() {
    let mut output = Vec::new();
    install(&mut output, "template_copy_fixture_login").unwrap();
    let output = String::from_utf8(output).unwrap();
    let [(table, key, filter, [current])] =
        luminovia_backend::invoice_repository::creator_copy_hooks()
    else {
        panic!("one creator template copy signature");
    };
    assert_eq!(
        (*table, *key, *filter),
        ("public.course_templates", "id", "all")
    );
    let previous = sql::CREATED_CREATOR_COPY_TEMPLATES;
    assert_ne!(previous, *current);
    let allowed = activity_rules(&output)
        .find(|line| line.contains("'course_templates' AND"))
        .unwrap();
    for command in [previous, *current] {
        assert!(allowed.contains(&format!("'{}'", activity_fingerprint(command))));
    }
}

#[test]
fn previous_writer_signatures_are_limited_to_their_own_resources() {
    let mut output = Vec::new();
    install(&mut output, "rolling_update_login").unwrap();
    let output = String::from_utf8(output).unwrap();
    for (table, count) in [
        ("private.course_class_assignments", 1),
        ("private.course_exam_settings", 1),
        ("private.learning_program_courses", 2),
        ("private.learning_program_members", 1),
        ("private.learning_programs", 4),
    ] {
        let kind = table.strip_prefix("private.").unwrap();
        let line = activity_rules(&output)
            .find(|l| l.contains(&format!("'{kind}' AND")))
            .expect("missing activity rule");
        assert_eq!(prior_activity(table).len(), count);
        for hash in prior_activity(table) {
            assert!(line.contains(hash));
            assert_eq!(
                activity_rules(&output).filter(|l| l.contains(hash)).count(),
                1
            );
        }
        for query in hooks().filter(|h| h.0 == table).flat_map(|h| h.3) {
            assert!(line.contains(&format!("'{}'", activity_fingerprint(query))));
        }
    }
}
