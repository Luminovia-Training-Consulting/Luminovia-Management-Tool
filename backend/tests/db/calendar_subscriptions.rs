//! Ported from `scripts/calendar-subscriptions-db-tests.mjs`.
//! Verifies calendar subscription identity/revocation, private opt-in, company-block filtering,
//! current lecturer-role revocation, stable rotation, CAS, suspension, expiry, and upgrade safety.

use std::fmt::Write as _;

use serde_json::{Value, json};

use crate::qa;
use crate::qa::QaError;
use crate::qa::contracts::assert_lms_response as assert_rpc_response;
use crate::qa::db::{
    TestDatabase, TestDatabaseOptions, q, with_default_test_database, with_test_database,
};
use crate::qa::util::{random_uuid, read_migration_text, sha256_hex};

fn token() -> String {
    let mut bytes = [0_u8; 32];
    getrandom::fill(&mut bytes).expect("OS CSPRNG available");
    let mut out = String::with_capacity(64);
    for b in bytes {
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

fn hash(value: &str) -> String {
    sha256_hex(value.as_bytes())
}

fn assert_err_matches(res: Result<impl std::fmt::Debug, QaError>, pattern: &str) {
    let err = res.expect_err(&format!("expected error matching {pattern}"));
    assert!(err.matches(pattern), "expected {pattern}, got: {err}");
}

fn item_ids(snapshot: &Value) -> Vec<String> {
    snapshot["items"]
        .as_array()
        .expect("snapshot.items array")
        .iter()
        .map(|item| {
            item["id"]
                .as_str()
                .expect("snapshot item id string")
                .to_owned()
        })
        .collect()
}

struct CalendarFixture {
    db: std::sync::Arc<TestDatabase>,
    owner: String,
    peer: String,
    admin: String,
    assignment: String,
    private_event: String,
    organisation: String,
    claim: String,
}

impl CalendarFixture {
    async fn setup(db: std::sync::Arc<TestDatabase>) -> Result<Self, QaError> {
        let owner = random_uuid();
        let peer = random_uuid();
        let admin = random_uuid();

        db.sql(&format!(
            "insert into auth.users(id,email) values({},'subscription-owner@example.invalid'),({},'subscription-peer@example.invalid'),({},'subscription-admin@example.invalid');insert into public.user_roles(user_id,role) values({},'lecturer'),({},'lecturer'),({},'admin')",
            q(&owner),
            q(&peer),
            q(&admin),
            q(&owner),
            q(&peer),
            q(&admin),
        ))
        .await?;

        let job = random_uuid();
        let claim = random_uuid();
        let assignment = random_uuid();
        let private_event = random_uuid();
        let organisation = random_uuid();
        let template = random_uuid();
        let course_run = random_uuid();

        db.sql(&format!(
            "insert into public.organisations(id,name) values({},'Fictional calendar company');insert into public.course_templates(id,title) values({},'Fictional calendar course');insert into public.course_runs(id,template_id,organisation_id,published) values({},{},{},true);insert into public.jobs(id,course_run_id,title,customer_name,delivery_type,status,amount,currency,rate_unit,total_amount,terms) values({},{},'Fictional teaching day','Fictional academy','online','filled',100,'EUR','fixed_total',100,'Fictional terms');insert into public.job_claims(id,job_id,lecturer_id,idempotency_key,amount,currency,rate_unit,total_amount,terms,terms_version) values({},{},{},{},100,'EUR','fixed_total',100,'Fictional terms',1);insert into public.assignment_sessions(id,claim_id,lecturer_id,starts_at,ends_at) values({},{},{},now()+interval '2 days',now()+interval '2 days 1 hour');insert into public.personal_events(id,user_id,title,starts_at,ends_at) values({},{},'PRIVATE OPT-IN EVENT',now()+interval '3 days',now()+interval '3 days 1 hour');insert into public.personal_events(user_id,title,starts_at,ends_at) values({},'FOREIGN EVENT',now()+interval '4 days',now()+interval '4 days 1 hour');",
            q(&organisation),
            q(&template),
            q(&course_run),
            q(&template),
            q(&organisation),
            q(&job),
            q(&course_run),
            q(&claim),
            q(&job),
            q(&owner),
            q(&random_uuid()),
            q(&assignment),
            q(&claim),
            q(&owner),
            q(&private_event),
            q(&owner),
            q(&peer),
        ))
        .await?;

        Ok(Self {
            db,
            owner,
            peer,
            admin,
            assignment,
            private_event,
            organisation,
            claim,
        })
    }

    async fn own(&self, id: &str, name: &str, args: &[String]) -> Result<Value, QaError> {
        self.db
            .actor_json(
                id,
                &format!(
                    "select coalesce(to_jsonb(public.{name}({})),'null'::jsonb)",
                    args.join(","),
                ),
            )
            .await
    }

    async fn service(&self, name: &str, args: &[String]) -> Result<Value, QaError> {
        self.db
            .sql_json(&format!(
                "begin;set local role service_role;select coalesce(to_jsonb(public.{name}({})),'null'::jsonb);commit;",
                args.join(","),
            ))
            .await
    }
}

#[tokio::test]
async fn db_calendar_subscriptions() {
    if !qa::require_portal_test_mode("db_calendar_subscriptions") {
        return;
    }

    with_default_test_database("calendar_subscription_test", |db| async move {
        let fx = CalendarFixture::setup(db.clone()).await?;

        let secret = token();
        let request = random_uuid();
        let create_args = vec![
            "null".to_owned(),
            q("Fictional calendar"),
            "false".to_owned(),
            q(&secret),
            "0".to_owned(),
            q(&request),
        ];

        let created = fx
            .own(&fx.owner, "save_calendar_subscription", &create_args)
            .await?;
        assert_rpc_response("save_calendar_subscription", &created)?;
        let owner_list = fx
            .own(&fx.owner, "my_calendar_subscriptions", &[])
            .await?;
        assert_rpc_response("my_calendar_subscriptions", &owner_list)?;

        assert_eq!(created["include_private"], false);
        assert_eq!(
            fx.own(&fx.peer, "my_calendar_subscriptions", &[]).await?,
            json!([])
        );
        assert_eq!(
            fx.own(&fx.admin, "my_calendar_subscriptions", &[]).await?,
            json!([])
        );
        assert!(!owner_list.to_string().contains(&secret));

        let created_id = created["id"]
            .as_str()
            .ok_or_else(|| QaError::new("missing created.id"))?;
        let created_version = created["version"]
            .as_i64()
            .ok_or_else(|| QaError::new("missing created.version"))?;
        assert_eq!(
            db.sql(&format!(
                "select token_hash from private.calendar_subscriptions where id={}",
                q(created_id),
            ))
            .await?,
            hash(&secret)
        );
        assert_eq!(
            fx.own(&fx.owner, "save_calendar_subscription", &create_args)
                .await?,
            created
        );

        let mut conflict_args = create_args[..3].to_vec();
        conflict_args.extend([q(&token()), "0".to_owned(), q(&request)]);
        assert_err_matches(
            fx.own(&fx.owner, "save_calendar_subscription", &conflict_args)
                .await,
            "22023",
        );

        assert_err_matches(
            db.actor(&fx.admin, "select * from private.calendar_subscriptions")
                .await,
            "permission denied",
        );
        assert_err_matches(
            fx.own(
                &fx.peer,
                "revoke_calendar_subscription",
                &[q(created_id), created_version.to_string()],
            )
            .await,
            "42501",
        );
        assert_err_matches(
            fx.own(
                &fx.owner,
                "calendar_subscription_snapshot",
                &[q(&hash(&secret))],
            )
            .await,
            "permission denied",
        );

        let snapshot = fx
            .service("calendar_subscription_snapshot", &[q(&hash(&secret))])
            .await?;
        assert_eq!(
            snapshot["items"].as_array().map(Vec::len),
            Some(1),
            "expected 1 item in snapshot"
        );
        assert_eq!(snapshot["items"][0]["id"], fx.assignment);
        assert!(!snapshot.to_string().contains("PRIVATE OPT-IN EVENT"));
        assert_eq!(
            fx.service("calendar_subscription_snapshot", &[q(&hash(&token()))])
                .await?,
            Value::Null
        );

        let renewed_secret = token();
        let rotation = random_uuid();
        let rotation_args = vec![
            q(created_id),
            q("Fictional private calendar"),
            "true".to_owned(),
            q(&renewed_secret),
            created_version.to_string(),
            q(&rotation),
        ];
        let renewed = fx
            .own(&fx.owner, "save_calendar_subscription", &rotation_args)
            .await?;
        assert_eq!(renewed["version"], 2);
        let renewed_version = renewed["version"]
            .as_i64()
            .ok_or_else(|| QaError::new("missing renewed.version"))?;
        assert_eq!(
            fx.service("recheck_calendar_subscription", &[q(&hash(&secret))])
                .await?,
            json!(false)
        );
        assert_eq!(
            fx.service(
                "calendar_subscription_snapshot",
                &[q(&hash(&renewed_secret))],
            )
            .await?["items"]
                .as_array()
                .map(Vec::len),
            Some(2)
        );

        db.sql(&format!(
            "insert into private.company_lecturer_blocks(organisation_id,lecturer_id,blocked,version) values({},{},true,1)",
            q(&fx.organisation),
            q(&fx.owner),
        ))
        .await?;
        let blocked_snap = fx
            .service(
                "calendar_subscription_snapshot",
                &[q(&hash(&renewed_secret))],
            )
            .await?;
        assert_eq!(
            item_ids(&blocked_snap),
            vec![fx.private_event.clone()],
            "An active company block hides teaching entries but leaves opted-in private events visible"
        );

        db.sql(&format!(
            "update private.company_lecturer_blocks set blocked=false,version=2 where organisation_id={} and lecturer_id={}",
            q(&fx.organisation),
            q(&fx.owner),
        ))
        .await?;
        let unblocked_snap = fx
            .service(
                "calendar_subscription_snapshot",
                &[q(&hash(&renewed_secret))],
            )
            .await?;
        assert_eq!(
            item_ids(&unblocked_snap),
            vec![fx.assignment.clone(), fx.private_event.clone()],
            "Releasing the company block restores the still-authorised teaching entry"
        );
        assert!(!unblocked_snap.to_string().contains("FOREIGN EVENT"));

        assert_eq!(
            fx.own(&fx.owner, "save_calendar_subscription", &rotation_args)
                .await?,
            renewed,
            "A confirmed rotation retry cannot mint another version or lose its URL"
        );
        assert_err_matches(
            fx.own(
                &fx.owner,
                "save_calendar_subscription",
                &[
                    q(created_id),
                    q("Stale"),
                    "false".to_owned(),
                    q(&token()),
                    "1".to_owned(),
                    q(&random_uuid()),
                ],
            )
            .await,
            "PT409",
        );

        assert_eq!(
            fx.own(
                &fx.owner,
                "revoke_calendar_subscription",
                &[q(created_id), renewed_version.to_string()],
            )
            .await?,
            json!(true)
        );
        assert_err_matches(
            fx.own(
                &fx.owner,
                "revoke_calendar_subscription",
                &[q(created_id), renewed_version.to_string()],
            )
            .await,
            "PT409",
        );
        assert_eq!(
            fx.service(
                "recheck_calendar_subscription",
                &[q(&hash(&renewed_secret))],
            )
            .await?,
            json!(false)
        );
        assert_eq!(
            fx.service(
                "calendar_subscription_snapshot",
                &[q(&hash(&renewed_secret))],
            )
            .await?,
            Value::Null
        );

        let next = token();
        let next_item = fx
            .own(
                &fx.owner,
                "save_calendar_subscription",
                &[
                    "null".to_owned(),
                    q("Suspension test"),
                    "false".to_owned(),
                    q(&next),
                    "0".to_owned(),
                    q(&random_uuid()),
                ],
            )
            .await?;
        let next_item_id = next_item["id"]
            .as_str()
            .ok_or_else(|| QaError::new("missing next_item.id"))?;
        db.sql(&format!(
            "update public.profiles set active=false where id={}",
            q(&fx.owner),
        ))
        .await?;
        assert_eq!(
            fx.service("calendar_subscription_snapshot", &[q(&hash(&next))])
                .await?,
            Value::Null
        );
        assert_err_matches(
            fx.own(&fx.owner, "my_calendar_subscriptions", &[]).await,
            "42501",
        );

        db.sql(&format!(
            "update public.profiles set active=true where id={};update private.calendar_subscriptions set expires_at=now()-interval '1 minute' where id={}",
            q(&fx.owner),
            q(next_item_id),
        ))
        .await?;
        assert_eq!(
            fx.service("calendar_subscription_snapshot", &[q(&hash(&next))])
                .await?,
            Value::Null
        );

        let role_revocation_secret = token();
        fx.own(
            &fx.owner,
            "save_calendar_subscription",
            &[
                "null".to_owned(),
                q("Role revocation fixture"),
                "true".to_owned(),
                q(&role_revocation_secret),
                "0".to_owned(),
                q(&random_uuid()),
            ],
        )
        .await?;
        assert_eq!(
            db.sql(&format!(
                "delete from public.user_roles where user_id={} and role='lecturer';select private.lecturer_user({})",
                q(&fx.owner),
                q(&fx.owner),
            ))
            .await?,
            "f"
        );
        let role_revoked_snapshot = fx
            .service(
                "calendar_subscription_snapshot",
                &[q(&hash(&role_revocation_secret))],
            )
            .await?;
        assert_eq!(
            item_ids(&role_revoked_snapshot),
            vec![fx.private_event.clone()],
            "Role revocation removes teaching entries but retains explicitly opted-in own private events"
        );
        assert_eq!(
            fx.service(
                "recheck_calendar_subscription",
                &[q(&hash(&role_revocation_secret))],
            )
            .await?,
            json!(true),
            "A valid subscription remains usable while its owner account is active"
        );
        assert_eq!(
            db.sql(&format!(
                "select status from public.job_claims where id={}",
                q(&fx.claim),
            ))
            .await?,
            "confirmed",
            "Role revocation preserves the accepted claim"
        );
        assert_eq!(
            db.sql(&format!(
                "select count(*) from public.assignment_sessions where id={}",
                q(&fx.assignment),
            ))
            .await?,
            "1",
            "Role revocation preserves the assignment session"
        );

        println!(
            "PASS calendar subscription identity/revocation, private opt-in, company-block filtering, current lecturer-role revocation, stable rotation, CAS, suspension and expiry"
        );
        Ok(())
    })
    .await
    .expect("db_calendar_subscriptions failed");
}

#[tokio::test]
async fn db_calendar_subscriptions_upgrade() {
    if !qa::require_portal_test_mode("db_calendar_subscriptions_upgrade") {
        return;
    }

    with_test_database(
        "calendar_subscription_upgrade",
        TestDatabaseOptions::migrations_through("20261126125500"),
        |db| async move {
            let fx = CalendarFixture::setup(db.clone()).await?;
            let secret = token();
            let subscription = fx
                .own(
                    &fx.owner,
                    "save_calendar_subscription",
                    &[
                        "null".to_owned(),
                        q("Fictional pre-upgrade subscription"),
                        "true".to_owned(),
                        q(&secret),
                        "0".to_owned(),
                        q(&random_uuid()),
                    ],
                )
                .await?;
            let subscription_id = subscription["id"]
                .as_str()
                .ok_or_else(|| QaError::new("missing subscription.id"))?
                .to_owned();

            let snapshot = || {
                let fx = &fx;
                let secret = &secret;
                async move {
                    fx.service("calendar_subscription_snapshot", &[q(&hash(secret))])
                        .await
                }
            };
            let stored = || {
                let db = db.clone();
                let subscription_id = subscription_id.clone();
                async move {
                    db.sql(&format!(
                        "select to_jsonb(s) from private.calendar_subscriptions s where id={}",
                        q(&subscription_id),
                    ))
                    .await
                }
            };

            let before = snapshot().await?;
            let stored_before = stored().await?;
            assert_eq!(
                item_ids(&before),
                vec![fx.assignment.clone(), fx.private_event.clone()]
            );

            db.sql(read_migration_text(
                "20261126130000_recheck_lecturer_role_for_calendar_feed.sql",
            )?)
            .await?;

            assert_eq!(
                snapshot().await?,
                before,
                "The same active token retains its original scope after upgrade"
            );
            for schema in ["private", "public"] {
                let routine = q(&format!("{schema}.calendar_subscription_snapshot(text)"));
                for role in ["anon", "authenticated", "service_role"] {
                    let expected = if role == "service_role" { "t" } else { "f" };
                    assert_eq!(
                        db.sql(&format!(
                            "select has_function_privilege({},{routine},'execute')",
                            q(role),
                        ))
                        .await?,
                        expected,
                        "Snapshot grants remain service-only in {schema} for {role}"
                    );
                }
            }

            db.sql(&format!(
                "delete from public.user_roles where user_id={} and role='lecturer'",
                q(&fx.owner),
            ))
            .await?;
            let after_revocation = snapshot().await?;
            assert_eq!(
                item_ids(&after_revocation),
                vec![fx.private_event.clone()]
            );
            assert_eq!(
                stored().await?,
                stored_before,
                "Neither the upgrade nor the role change rewrites the subscription"
            );
            println!(
                "PASS calendar subscription forward upgrade preserves the existing token and grants and removes teaching entries after role revocation"
            );
            Ok(())
        },
    )
    .await
    .expect("db_calendar_subscriptions_upgrade failed");
}
