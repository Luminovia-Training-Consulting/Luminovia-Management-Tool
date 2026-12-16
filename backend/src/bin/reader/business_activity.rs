//! Only commands compiled into this writer can supply a corresponding event.
//! An authenticated browser, another login, a nested trigger or a different
//! statement always takes the original trigger path.
#[path = "../../business_activity_sql.rs"]
pub(super) mod sql;
use sha2::{Digest, Sha256};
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

type Registered = (
    &'static str,
    &'static str,
    &'static str,
    &'static [sql::Signature],
);

fn registered() -> impl Iterator<Item = &'static Registered> {
    sql::HOOKS
        .iter()
        .chain(sql::ADDITIONAL)
        .chain(sql::COMPOUND)
}

fn digest(signature: sql::Signature) -> std::borrow::Cow<'static, str> {
    match signature {
        sql::Signature::Prior(pin) => pin.into(),
        sql::Signature::Statement(text) => format!("{:x}", Sha256::digest(text.as_bytes())).into(),
    }
}

#[test]
fn registered_signatures_keep_original_table_scope_and_order() {
    // Snapshot of the fully expanded beacef5 writer commands, before pinning.
    let mut snapshot = Sha256::new();
    let mut count = 0;
    for &(table, key, filter, commands) in registered() {
        for &command in commands {
            snapshot.update(format!("{table}|{key}|{filter}|{}\n", digest(command)));
            count += 1;
        }
    }
    assert_eq!(count, 291);
    assert_eq!(
        format!("{:x}", snapshot.finalize()),
        "007fab8458feaa3819014c76e4fd149b187531dee5c037efc7e18a608e38f11d"
    );
}

pub(crate) fn trigger_pins() -> Vec<(String, String, String, String)> {
    let mut tables = std::collections::BTreeSet::new();
    for table in registered().map(|h| h.0).chain(hooks().map(|h| h.0)) {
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
    let writer = format!(
        "session_user='{login}'::name and current_user='authenticated'::name and pg_trigger_depth()=0"
    );
    let fingerprint = "encode(sha256(convert_to(current_query(),'UTF8')),'hex')";
    let mut allowed = Vec::new();
    let mut by_table = std::collections::BTreeMap::new();
    // Keep each group's replacements after its original commands. The
    // generated trigger definition is sealed, so order is significant.
    let legacy =
        registered().map(|&(table, key, filter, items)| (table, key, filter, items, &[][..]));
    let current = hooks().map(|&(table, key, filter, items)| (table, key, filter, &[][..], items));
    for (table, key, filter, registered, generated) in legacy.chain(current) {
        let (original_key, original_filter, queries) =
            by_table.entry(table).or_insert((key, filter, Vec::new()));
        if *original_key != key || *original_filter != filter {
            return Err(io::Error::other("conflicting activity metadata"));
        }
        let commands = registered
            .iter()
            .copied()
            .chain(generated.iter().copied().map(sql::Signature::Statement));
        queries.extend(commands.clone());
        queries.extend(commands.filter_map(|s| {
            match s {
                sql::Signature::Prior(_) => None,
                sql::Signature::Statement(text) => {
                    luminovia_backend::invoice_repository::CourseWrite::replacement(text)
                        .map(sql::Signature::Statement)
                }
            }
        }));
    }
    for (table, (key, filter, commands)) in by_table {
        let hashes = commands
            .iter()
            .map(|&q| format!("'{}'", digest(q)))
            .chain(prior_activity(table).iter().map(|hash| format!("'{hash}'")))
            .collect::<Vec<_>>()
            .join(",");
        let matched = format!("{fingerprint} in ({hashes})");
        let kind = table
            .split_once('.')
            .ok_or_else(|| io::Error::other("invalid activity table"))?
            .1;
        allowed.push(format!("(resource_kind='{kind}' and {matched})"));
        let shape = format!(
            "CREATE TRIGGER capture_business_activity AFTER INSERT OR DELETE OR UPDATE ON {table} FOR EACH ROW"
        );
        let call =
            format!("EXECUTE FUNCTION private.capture_business_activity('{key}', '{filter}')");
        let seal = format!(
            "'Luminovia Rust business activity {login} v1 '||encode(sha256(convert_to(pg_get_triggerdef(t.oid),'UTF8')),'hex')"
        );
        writeln!(
            out,
            r#"select (case when exists(select from pg_trigger t where t.tgrelid='{table}'::regclass
 and t.tgname='capture_business_activity' and not t.tgisinternal and t.tgenabled='O'
 and t.tgfoid='private.capture_business_activity()'::regprocedure
 and encode(sha256(convert_to(pg_get_functiondef(t.tgfoid),'UTF8')),'hex')='{CAPTURE}'
 and (pg_get_triggerdef(t.oid)=$expected${shape} {call}$expected$
 or (starts_with(pg_get_triggerdef(t.oid),$start${shape} WHEN $start$)
 and obj_description(t.oid,'pg_trigger')=({seal}))))
 then '{login}' else '' end)::regrole;
create or replace trigger capture_business_activity after insert or delete or update on {table} for each row
 when (({writer} and {matched}) is not true)
 {call};
select format('comment on trigger capture_business_activity on {table} is %L',{seal})
 from pg_trigger t where t.tgrelid='{table}'::regclass and t.tgname='capture_business_activity'
 \gexec"#
        )?;
    }
    let allowed = allowed.join("\n or ");
    writeln!(
        out,
        r#"create or replace view private.command_business_activity with(security_barrier=true) as
 select actor_id,action,resource_id,resource_kind from private.administration_activity
 where {writer} and actor_id=auth.uid()
 and action in ('activity.'||resource_kind||'.created','activity.'||resource_kind||'.deleted','activity.'||resource_kind||'.updated')
 and ({allowed}) with local check option;
revoke all on private.command_business_activity from public,anon,authenticated,service_role;
grant insert(actor_id,action,resource_id,resource_kind) on private.command_business_activity to authenticated;"#
    )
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
    let hashes =
        [previous, *current].map(|query| format!("'{:x}'", Sha256::digest(query.as_bytes())));
    assert_ne!(hashes[0], hashes[1]);
    let gate = format!(
        "resource_kind='support_messages' and encode(sha256(convert_to(current_query(),'UTF8')),'hex') in ({},{})",
        hashes[0], hashes[1]
    );
    assert!(output.contains(&gate));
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
    let allowed = output
        .lines()
        .find(|line| line.contains("resource_kind='portal_announcements' and"))
        .unwrap();
    for query in [
        sql::CREATED_ASSIST_EDIT_NOTICES,
        sql::UPDATED_ASSIST_EDIT_NOTICES,
    ]
    .into_iter()
    .chain(current.iter().copied())
    {
        assert!(allowed.contains(&format!("'{:x}'", Sha256::digest(query.as_bytes()))));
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
            [previous, current].map(|query| format!("'{:x}'", Sha256::digest(query.as_bytes())));
        assert_ne!(previous, current);
        let kind = table.split_once('.').unwrap().1;
        let allowed = output
            .lines()
            .find(|line| line.contains(&format!("resource_kind='{kind}' and")))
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
    let allowed = output
        .lines()
        .find(|line| line.contains("resource_kind='jobs' and"))
        .unwrap();
    let old = sql::REVIEWED_UPDATED_IMPORT_JOBS;
    let new = luminovia_backend::invoice_repository::filled_job_statement();
    assert_ne!(old, new);
    for command in [old, new] {
        assert!(allowed.contains(&format!("'{:x}'", Sha256::digest(command.as_bytes()))));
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
    let allowed = output
        .lines()
        .find(|line| line.contains("resource_kind='support_tickets' and"))
        .unwrap();
    for (previous, current) in [
        (sql::CREATED_ASSIST_WRITE_TICKETS, *create),
        (sql::UPDATED_ASSIST_UPDATE_TICKET, *update),
    ] {
        assert_ne!(previous, current);
        for command in [previous, current] {
            assert!(allowed.contains(&format!("'{:x}'", Sha256::digest(command.as_bytes()))));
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
    let allowed = output
        .lines()
        .find(|line| line.contains("resource_kind='course_classes' and"))
        .unwrap();
    for command in [previous, current] {
        assert!(allowed.contains(&format!("'{:x}'", Sha256::digest(command.as_bytes()))));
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
    let allowed = output
        .lines()
        .find(|line| line.contains("resource_kind='course_templates' and"))
        .unwrap();
    for command in [previous, *current] {
        assert!(allowed.contains(&format!("'{:x}'", Sha256::digest(command.as_bytes()))));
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
        let line = output
            .lines()
            .find(|l| l.contains(&format!("resource_kind='{kind}' and")))
            .expect("missing activity rule");
        assert_eq!(prior_activity(table).len(), count);
        for hash in prior_activity(table) {
            assert!(line.contains(hash));
            assert_eq!(
                output
                    .lines()
                    .filter(|l| l.contains("resource_kind='") && l.contains(hash))
                    .count(),
                1
            );
        }
        for query in hooks().filter(|h| h.0 == table).flat_map(|h| h.3) {
            assert!(line.contains(&format!("'{:x}'", Sha256::digest(query.as_bytes()))));
        }
    }
}
