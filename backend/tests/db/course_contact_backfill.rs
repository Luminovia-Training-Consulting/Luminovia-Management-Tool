//! Ported from `scripts/course-contact-backfill-db-tests.mjs`.
//! Rehearse the course contact migration against the preceding PostgreSQL schema.

use std::collections::BTreeMap;

use serde_json::{Map, Value, json};

use crate::qa;
use crate::qa::QaError;
use crate::qa::db::{TestDatabase, TestDatabaseOptions, q, with_test_database};
use crate::qa::util::{random_uuid, read_migration_text};

#[derive(Clone, Copy)]
enum Schedule {
    Future,
    Ongoing,
    Past,
    None,
}

impl Schedule {
    fn dates_sql(self) -> &'static str {
        match self {
            Self::Future => "now() + interval '1 day', now() + interval '2 days'",
            Self::Ongoing => "now() - interval '1 hour', now() + interval '1 hour'",
            Self::Past => "now() - interval '2 days', now() - interval '1 day'",
            Self::None => "",
        }
    }
}

struct CaseSpec {
    name: &'static str,
    company: &'static str,
    expected: Option<(Option<String>, i64)>,
    existing: Option<(Option<String>, i64)>,
    schedule: Schedule,
    archived: bool,
}

fn assert_rejects<T: std::fmt::Debug>(res: Result<T, QaError>, pattern: &str) {
    let err = res.expect_err(&format!("expected failure matching {pattern}"));
    assert!(err.matches(pattern), "expected {pattern}, got: {err}");
}

async fn settings_map(db: &TestDatabase) -> Result<Value, QaError> {
    db.sql_json(
        "select jsonb_object_agg(run_id,jsonb_build_array(contact_id,version))::text
         from private.course_workspace_settings",
    )
    .await
}

async fn audit_count(db: &TestDatabase) -> Result<String, QaError> {
    db.sql(
        "select count(*) from private.administration_activity
         where action='course.contact_changed'",
    )
    .await
}

#[tokio::test]
async fn db_course_contact_backfill() {
    if !qa::require_portal_test_mode("db_course_contact_backfill") {
        return;
    }

    let migration = read_migration_text("20261206111329_backfill_active_course_contacts.sql")
        .expect("backfill migration must exist");

    with_test_database(
        "course_contact_backfill",
        TestDatabaseOptions::migrations_through("20261206103500"),
        move |db| async move {
            let company_names = [
                "dispatch",
                "sole",
                "ambiguous",
                "unreachable",
                "cleared",
                "archivedContact",
                "foreignContact",
                "archivedCompany",
            ];
            let companies: BTreeMap<&str, String> = company_names
                .iter()
                .map(|&name| (name, random_uuid()))
                .collect();

            let contact_default = random_uuid();
            let contact_other = random_uuid();
            let contact_phone = random_uuid();
            let contact_archived = random_uuid();
            let contact_archived_default = random_uuid();
            let contact_foreign = random_uuid();

            let cases = [
                CaseSpec {
                    name: "dispatch",
                    company: "dispatch",
                    expected: Some((Some(contact_default.clone()), 1)),
                    existing: None,
                    schedule: Schedule::Future,
                    archived: false,
                },
                CaseSpec {
                    name: "ongoing",
                    company: "sole",
                    expected: Some((Some(contact_phone.clone()), 1)),
                    existing: None,
                    schedule: Schedule::Ongoing,
                    archived: false,
                },
                CaseSpec {
                    name: "blank",
                    company: "sole",
                    expected: Some((Some(contact_phone.clone()), 1)),
                    existing: Some((None, 0)),
                    schedule: Schedule::Future,
                    archived: false,
                },
                CaseSpec {
                    name: "clearedCourse",
                    company: "sole",
                    expected: Some((None, 4)),
                    existing: Some((None, 4)),
                    schedule: Schedule::Future,
                    archived: false,
                },
                CaseSpec {
                    name: "explicitCourse",
                    company: "dispatch",
                    expected: Some((Some(contact_other.clone()), 3)),
                    existing: Some((Some(contact_other.clone()), 3)),
                    schedule: Schedule::Future,
                    archived: false,
                },
                CaseSpec {
                    name: "archivedExplicit",
                    company: "sole",
                    expected: Some((Some(contact_archived.clone()), 2)),
                    existing: Some((Some(contact_archived.clone()), 2)),
                    schedule: Schedule::Future,
                    archived: false,
                },
                CaseSpec {
                    name: "ended",
                    company: "sole",
                    expected: Some((None, 0)),
                    existing: Some((None, 0)),
                    schedule: Schedule::Past,
                    archived: false,
                },
                CaseSpec {
                    name: "unscheduled",
                    company: "sole",
                    expected: None,
                    existing: None,
                    schedule: Schedule::None,
                    archived: false,
                },
                CaseSpec {
                    name: "archivedCourse",
                    company: "sole",
                    expected: None,
                    existing: None,
                    schedule: Schedule::Future,
                    archived: true,
                },
                CaseSpec {
                    name: "archivedCompany",
                    company: "archivedCompany",
                    expected: None,
                    existing: None,
                    schedule: Schedule::Future,
                    archived: false,
                },
                CaseSpec {
                    name: "ambiguous",
                    company: "ambiguous",
                    expected: None,
                    existing: None,
                    schedule: Schedule::Future,
                    archived: false,
                },
                CaseSpec {
                    name: "unreachable",
                    company: "unreachable",
                    expected: None,
                    existing: None,
                    schedule: Schedule::Future,
                    archived: false,
                },
                CaseSpec {
                    name: "clearedDefault",
                    company: "cleared",
                    expected: None,
                    existing: None,
                    schedule: Schedule::Future,
                    archived: false,
                },
                CaseSpec {
                    name: "archivedDefault",
                    company: "archivedContact",
                    expected: None,
                    existing: None,
                    schedule: Schedule::Future,
                    archived: false,
                },
                CaseSpec {
                    name: "wrongOrganisationDefault",
                    company: "foreignContact",
                    expected: None,
                    existing: None,
                    schedule: Schedule::Future,
                    archived: false,
                },
            ];

            let runs: BTreeMap<&str, String> = cases
                .iter()
                .map(|c| (c.name, random_uuid()))
                .collect();
            let template = random_uuid();
            let admin = random_uuid();
            let foreign = random_uuid();

            let orgs_sql = company_names
                .iter()
                .map(|&name| {
                    format!(
                        "({},{},{})",
                        q(&companies[name]),
                        q(&format!("Fixture {name}")),
                        if name == "archivedCompany" {
                            "now()"
                        } else {
                            "null"
                        },
                    )
                })
                .collect::<Vec<_>>()
                .join(",");
            let runs_sql = cases
                .iter()
                .map(|c| {
                    format!(
                        "({},{},{},{})",
                        q(&runs[c.name]),
                        q(&template),
                        q(&companies[c.company]),
                        if c.archived { "now()" } else { "null" },
                    )
                })
                .collect::<Vec<_>>()
                .join(",");
            let sessions_sql = cases
                .iter()
                .filter(|c| !matches!(c.schedule, Schedule::None))
                .map(|c| format!("({},{})", q(&runs[c.name]), c.schedule.dates_sql()))
                .collect::<Vec<_>>()
                .join(",");
            let existing_sql = cases
                .iter()
                .filter_map(|c| {
                    c.existing.as_ref().map(|(contact, version)| {
                        format!(
                            "({},{},{version})",
                            q(&runs[c.name]),
                            contact.as_deref().map(q).unwrap_or_else(|| "null".to_owned()),
                        )
                    })
                })
                .collect::<Vec<_>>()
                .join(",");

            db.sql(&format!(
                "insert into auth.users(id,email,email_confirmed_at) values
                  ({admin},'staff@example.invalid',now()), ({foreign},'foreign@example.invalid',now());
                 insert into public.user_roles(user_id,role) values ({admin},'admin'), ({foreign},'client');
                 insert into public.organisations(id,name,archived_at) values
                  {orgs_sql};
                 insert into public.client_organisation_memberships(user_id,organisation_id)
                  values ({foreign},{foreign_contact_org});
                 insert into private.company_premium_settings(organisation_id,enabled) values ({sole_org},true);
                 insert into public.organisation_contacts(id,organisation_id,name,email,phone,archived_at) values
                  ({contact_default},{dispatch_org},'Dispatch default','dispatch@example.invalid','',null),
                  ({contact_other},{dispatch_org},'Other staff','other@example.invalid','',null),
                  ({contact_phone},{sole_org},'Sole reachable','','+49 (40) 123-456',null),
                  ({contact_archived},{sole_org},'Archived explicit','old@example.invalid','',now()),
                  ({contact_foreign},{foreign_contact_org},'Foreign staff','foreign@example.invalid','',null),
                  ({r1},{sole_org},'Malformed','invalid','+49 office',null),
                  ({r2},{ambiguous_org},'First reachable','first@example.invalid','',null),
                  ({r3},{ambiguous_org},'Second reachable','second@example.invalid','',null),
                  ({r4},{unreachable_org},'No communication details','','',null),
                  ({r5},{cleared_org},'Cleared default','cleared@example.invalid','',null),
                  ({r6},{archived_contact_org},'An alternative','alternative@example.invalid','',null),
                  ({contact_archived_default},{archived_contact_org},'Previously configured','previous@example.invalid','',now()),
                  ({r7},{archived_company_org},'Archived company only','archived@example.invalid','',null);
                 insert into private.company_dispatch_settings(organisation_id,contact_id) values
                  ({dispatch_org},{contact_default}), ({cleared_org},null),
                  ({archived_contact_org},{contact_archived_default}),
                  ({foreign_contact_org},{contact_default});
                 insert into public.course_templates(id,title) values ({template},'Fictional training');
                 insert into public.course_runs(id,template_id,organisation_id,archived_at) values
                  {runs_sql};
                 insert into public.course_sessions(course_run_id,starts_at,ends_at) values
                  {sessions_sql};
                 insert into private.course_workspace_settings(run_id,contact_id,version) values
                  {existing_sql};",
                admin = q(&admin),
                foreign = q(&foreign),
                foreign_contact_org = q(&companies["foreignContact"]),
                sole_org = q(&companies["sole"]),
                dispatch_org = q(&companies["dispatch"]),
                ambiguous_org = q(&companies["ambiguous"]),
                unreachable_org = q(&companies["unreachable"]),
                cleared_org = q(&companies["cleared"]),
                archived_contact_org = q(&companies["archivedContact"]),
                archived_company_org = q(&companies["archivedCompany"]),
                contact_default = q(&contact_default),
                contact_other = q(&contact_other),
                contact_phone = q(&contact_phone),
                contact_archived = q(&contact_archived),
                contact_archived_default = q(&contact_archived_default),
                contact_foreign = q(&contact_foreign),
                template = q(&template),
                r1 = q(&random_uuid()),
                r2 = q(&random_uuid()),
                r3 = q(&random_uuid()),
                r4 = q(&random_uuid()),
                r5 = q(&random_uuid()),
                r6 = q(&random_uuid()),
                r7 = q(&random_uuid()),
            ))
            .await?;

            db.sql(migration).await?;

            let mut expected_map = Map::new();
            for case in &cases {
                if let Some((contact, version)) = &case.expected {
                    expected_map.insert(
                        runs[case.name].clone(),
                        json!([contact, version]),
                    );
                }
            }
            let expected = Value::Object(expected_map);
            assert_eq!(settings_map(&db).await?, expected);

            let workspace = format!("select public.course_workspace({})::text", q(&runs["ongoing"]));
            let staff_view = db.actor_json(&admin, &workspace).await?;
            assert_eq!(staff_view["selected_contact_id"], contact_phone);
            assert_eq!(staff_view["contact"]["phone"], "+49 (40) 123-456");
            assert_rejects(db.actor(&foreign, &workspace).await, "42501");

            let audit_before_retry = audit_count(&db).await?;
            db.sql(migration).await?;
            assert_eq!(settings_map(&db).await?, expected);
            assert_eq!(audit_count(&db).await?, audit_before_retry);
            println!("PASS course-contact backfill, scoped workspace read and idempotent audit");
            Ok(())
        },
    )
    .await
    .expect("db_course_contact_backfill failed");
}
