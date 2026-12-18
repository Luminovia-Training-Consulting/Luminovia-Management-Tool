//! Ported from `scripts/assignment-finance-export-db-tests.mjs`.
//! Prove multi-assignment selection, exact original amounts and privilege boundaries in PostgreSQL.

use serde_json::{Value, json};

use crate::qa;
use crate::qa::QaError;
use crate::qa::db::{TestDatabase, q, with_default_test_database};
use crate::qa::util::random_uuid;

struct SessionFixture {
    from: &'static str,
    to: &'static str,
    released: bool,
}

struct AssignmentFixture {
    currency: &'static str,
    amount: &'static str,
    sessions: Vec<SessionFixture>,
    job: String,
    claim: String,
}

async fn read_export(
    db: &TestDatabase,
    id: &str,
    from: &str,
    through: &str,
) -> Result<Value, QaError> {
    let raw = db
        .actor_with_aal(
            id,
            "aal2",
            &format!(
                "select public.assignment_finance_export({},{})",
                q(from),
                q(through)
            ),
        )
        .await?;
    Ok(serde_json::from_str(&raw)?)
}

fn assert_code<T: std::fmt::Debug>(res: Result<T, QaError>, code: &str) {
    let err = res.expect_err(&format!("expected failure {code}"));
    assert!(err.matches(code), "expected {code}, got {err}");
}

#[tokio::test]
async fn db_assignment_finance_export() {
    if !qa::require_portal_test_mode("db_assignment_finance_export") {
        return;
    }

    let container = std::env::var("PORTAL_DB_CONTAINER").unwrap_or_default();
    let container_ok = container
        .strip_prefix("supabase_db_luminovia-portal-test-")
        .is_some_and(|hex| {
            !hex.is_empty() && hex.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
        });
    assert!(
        container_ok,
        "expected PORTAL_DB_CONTAINER matching ^supabase_db_luminovia-portal-test-[a-f0-9]+$, got {container:?}"
    );

    with_default_test_database("assignment_finance_export", |db| async move {
        let finance = random_uuid();
        let admin = random_uuid();
        let teacher = random_uuid();
        let customer = random_uuid();
        let organisation = random_uuid();

        let fixtures = vec![
            AssignmentFixture {
                currency: "EUR",
                amount: "35.79",
                sessions: vec![
                    SessionFixture {
                        from: "2026-06-07 13:30Z",
                        to: "2026-06-07 14:30Z",
                        released: false,
                    },
                    SessionFixture {
                        from: "2026-06-08 03:00Z",
                        to: "2026-06-08 04:00Z",
                        released: false,
                    },
                ],
                job: random_uuid(),
                claim: random_uuid(),
            },
            AssignmentFixture {
                currency: "AUD",
                amount: "20.20",
                sessions: vec![SessionFixture {
                    from: "2026-06-08 01:00Z",
                    to: "2026-06-08 02:00Z",
                    released: true,
                }],
                job: random_uuid(),
                claim: random_uuid(),
            },
            AssignmentFixture {
                currency: "CHF",
                amount: "11.05",
                sessions: vec![],
                job: random_uuid(),
                claim: random_uuid(),
            },
            AssignmentFixture {
                currency: "USD",
                amount: "99.09",
                sessions: vec![SessionFixture {
                    from: "2026-06-08 14:00Z",
                    to: "2026-06-08 15:00Z",
                    released: false,
                }],
                job: random_uuid(),
                claim: random_uuid(),
            },
        ];

        let identities = [
            (&finance, "management"),
            (&admin, "admin"),
            (&teacher, "lecturer"),
            (&customer, "client"),
        ];
        let users_sql = identities
            .iter()
            .map(|(id, _)| format!("({},{},now())", q(id), q(&format!("{id}@example.invalid"))))
            .collect::<Vec<_>>()
            .join(",");
        let roles_sql = identities
            .iter()
            .map(|(id, role)| format!("({},{})", q(id), q(role)))
            .collect::<Vec<_>>()
            .join(",");

        db.sql(&format!(
            "\n    insert into auth.users(id,email,email_confirmed_at) values {users_sql};\n\
             insert into public.user_roles(user_id,role) values {roles_sql};\n\
             update public.profiles set time_zone='Australia/Brisbane' where id in ({},{});\n\
             insert into public.organisations(id,name) values ({},'Fictional finance organisation');\n  ",
            q(&finance),
            q(&admin),
            q(&organisation),
        ))
        .await?;

        for fixture in &fixtures {
            let title = format!("Fictional {} course", fixture.currency);
            let sessions_sql = fixture
                .sessions
                .iter()
                .map(|s| {
                    let released_sql = if s.released {
                        "'2026-06-07T08:00Z'"
                    } else {
                        "null"
                    };
                    format!(
                        "insert into public.assignment_sessions(id,claim_id,lecturer_id,starts_at,ends_at,released_at)\n        values (gen_random_uuid(),{},{},{},{},{released_sql});",
                        q(&fixture.claim),
                        q(&teacher),
                        q(s.from),
                        q(s.to),
                    )
                })
                .collect::<Vec<_>>()
                .join("\n");

            db.sql(&format!(
                "\n      insert into public.jobs(id,title,customer_name,delivery_type,amount,currency,rate_unit,total_amount,terms)\n      values ({},{},'Fictional finance organisation','online',{},{},'fixed_total',{},'Fictional terms');\n\
                 insert into public.job_claims(id,job_id,lecturer_id,idempotency_key,amount,currency,rate_unit,total_amount,terms,terms_version,created_at)\n      values ({},{},{},{},{},{},'fixed_total',{},'Fictional terms',1,'2026-06-08 10:00Z');\n\
                 {sessions_sql}\n    ",
                q(&fixture.job),
                q(&title),
                fixture.amount,
                q(fixture.currency),
                fixture.amount,
                q(&fixture.claim),
                q(&fixture.job),
                q(&teacher),
                q(&random_uuid()),
                fixture.amount,
                q(fixture.currency),
                fixture.amount,
            ))
            .await?;
        }

        let euro = &fixtures[0];
        db.sql(&format!(
            "\n    insert into private.claim_revenue_ledger(claim_id,job_id,organisation_id,lecturer_id,gross_amount,gross_total_amount,\n      platform_percent,platform_total_amount,lecturer_net_amount,lecturer_net_total_amount,currency)\n    values ({},{},{},{},50.80,50.80,29.55,15.01,35.79,35.79,'EUR')\n  ",
            q(&euro.claim),
            q(&euro.job),
            q(&organisation),
            q(&teacher),
        ))
        .await?;

        assert_code(
            read_export(&db, &teacher, "2026-06-08", "2026-06-08").await,
            "42501",
        );
        assert_code(
            read_export(&db, &customer, "2026-06-08", "2026-06-08").await,
            "42501",
        );
        assert_code(
            read_export(&db, &finance, "2026-04-01", "2026-08-01").await,
            "22023",
        );
        assert_code(
            read_export(&db, &finance, "2026-06-09", "2026-06-08").await,
            "22023",
        );
        assert_eq!(
            read_export(&db, &finance, "2026-06-10", "2026-06-10").await?["assignments"],
            json!([])
        );

        let report = read_export(&db, &finance, "2026-06-08", "2026-06-08").await?;
        assert_eq!(report["schema_version"], 1);
        assert_eq!(report["time_zone"], "Australia/Brisbane");
        assert_eq!(report["through"], "2026-06-08");

        let assignments = report["assignments"]
            .as_array()
            .ok_or_else(|| QaError::new("expected assignments array in export"))?;
        let summary: Vec<Value> = assignments
            .iter()
            .map(|entry| {
                json!([
                    entry["finance"]["currency"],
                    entry["finance"]["agreed_lecturer"],
                ])
            })
            .collect();
        assert_eq!(
            summary,
            vec![
                json!(["AUD", "20.20"]),
                json!(["CHF", "11.05"]),
                json!(["EUR", "35.79"]),
            ]
        );

        for entry in assignments {
            assert_eq!(entry["finance"]["agreed_customer"], Value::Null);
            let claim_id = entry["claim_id"]
                .as_str()
                .ok_or_else(|| QaError::new("expected string claim_id in export entry"))?;
            let reconciliation_raw = db
                .actor_with_aal(
                    &finance,
                    "aal2",
                    &format!(
                        "select public.assignment_finance_reconciliation({})",
                        q(claim_id)
                    ),
                )
                .await?;
            let reconciliation: Value = serde_json::from_str(&reconciliation_raw)?;
            assert_eq!(entry["finance"], reconciliation);
        }

        let admin_report = read_export(&db, &admin, "2026-06-08", "2026-06-08").await?;
        let gross = admin_report["assignments"]
            .as_array()
            .ok_or_else(|| QaError::new("expected assignments array in admin export"))?
            .iter()
            .find(|entry| entry["claim_id"].as_str() == Some(euro.claim.as_str()))
            .map(|entry| &entry["finance"])
            .ok_or_else(|| QaError::new("missing euro claim in admin export"))?;
        assert_eq!(gross["agreed_customer"], "50.80");
        assert_eq!(gross["contract_margin"], "15.01");

        println!(
            "PASS export spans dates and claims once, keeps original currencies and respects finance tiers"
        );
        Ok(())
    })
    .await
    .expect("db_assignment_finance_export failed");
}
