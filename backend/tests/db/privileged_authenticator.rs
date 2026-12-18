//! Ported from `scripts/privileged-authenticator-db-tests.mjs`.
//! Verifies staged authenticator activation, native assurance, administrator controls,
//! password priority, and actor/organisation boundaries across all editions.

use serde_json::{Map, Value, json};

use crate::qa;
use crate::qa::QaError;
use crate::qa::academy::{
    AcademyExpected, AcademyKeyPair, AcademyLimits, AcademyTerms, PrepareAcademyOptions,
    format_utc_millis, now_ms, prepare_academy_installation, sign_academy_licence,
};
use crate::qa::db::{q, with_default_test_database};
use crate::qa::util::random_uuid;

#[derive(Clone)]
struct RunOpts {
    aal: &'static str,
    session_id: Option<String>,
    metadata: Option<Value>,
    method: &'static str,
    path: &'static str,
}

impl Default for RunOpts {
    fn default() -> Self {
        Self {
            aal: "aal1",
            session_id: None,
            metadata: None,
            method: "POST",
            path: "/rpc/portal_access",
        }
    }
}

async fn run_privileged_authenticator_edition(edition: &str) -> Result<(), QaError> {
    let edition_owned = edition.to_owned();
    with_default_test_database("privileged_authenticator", move |db| async move {
        let edition = edition_owned.as_str();
        let installation = random_uuid();
        let admin = random_uuid();
        let peer_admin = random_uuid();
        let lecturer = random_uuid();
        let client = random_uuid();
        let participant = random_uuid();
        let guest = random_uuid();
        let future_admin = random_uuid();
        let admin_factor = random_uuid();
        let peer_admin_factor = random_uuid();
        let foreign_factor = random_uuid();
        let admin_session = random_uuid();
        let second_admin_session = random_uuid();
        let peer_admin_session = random_uuid();
        let wrong_factor_session = random_uuid();
        let phone_session = random_uuid();
        let pending_session = random_uuid();
        let admin_pending_factor = random_uuid();
        let company = random_uuid();
        let other_company = random_uuid();
        let template = random_uuid();
        let own_course = random_uuid();
        let foreign_course = random_uuid();

        let now = now_ms();
        let date = |days: i64| -> Result<String, QaError> {
            format_utc_millis(now + days * 86_400_000)
        };

        if edition != "internal" {
            let terms = AcademyTerms {
                installation_id: installation.clone(),
                edition: edition.to_owned(),
                release_commit: "ac".repeat(20),
                issued_at: date(-6)?,
                starts_at: date(-5)?,
                expires_at: date(4)?,
                grace_until: date(6)?,
                modules: ["lms".to_owned()],
                limits: AcademyLimits {
                    seat_count: 20,
                    storage_bytes: 2_000_000,
                    api_requests_per_minute: 60,
                },
            };
            let key = AcademyKeyPair::generate()?;
            let envelope = sign_academy_licence(&terms, &key.signing_key)?;
            prepare_academy_installation(
                &db,
                &PrepareAcademyOptions {
                    envelope,
                    public_key: key.verifying_key,
                    expected: AcademyExpected::from(&terms),
                    now_ms: Some(now),
                    first_administrator: None,
                    release_pdf_brand: None,
                },
            )
            .await?;
            db.sql(&format!(
                "select private.configure_academy_course_access({}, {}, true)",
                q(&installation),
                q(&terms.release_commit),
            ))
            .await?;
        }

        let actors = [
            &admin,
            &peer_admin,
            &lecturer,
            &client,
            &participant,
            &guest,
            &future_admin,
        ];
        let actor_values = actors
            .iter()
            .map(|user| format!("({},{},now())", q(user), q(&format!("{user}@example.invalid"))))
            .collect::<Vec<_>>()
            .join(",");

        db.sql(&format!(
            "\n      insert into auth.users(id, email, email_confirmed_at) values\n        {actor_values};\n      insert into public.user_roles(user_id, role) values ({adm}, 'admin'), ({padm}, 'admin'),\n        ({lec}, 'lecturer'), ({cli}, 'client'), ({prt}, 'participant'),\n        ({gst}, 'guest'), ({fadm}, 'lecturer');\n      insert into public.organisations(id, name) values ({cmp}, 'Campus One'), ({ocmp}, 'Campus Two');\n      insert into public.client_organisation_memberships(user_id, organisation_id) values ({cli}, {cmp});\n      insert into public.course_templates(id, title) values ({tpl}, 'Fictional course template');\n      insert into public.course_runs(id, template_id, organisation_id) values\n        ({own}, {tpl}, {cmp}), ({fgn}, {tpl}, {ocmp});\n    ",
            adm = q(&admin),
            padm = q(&peer_admin),
            lec = q(&lecturer),
            cli = q(&client),
            prt = q(&participant),
            gst = q(&guest),
            fadm = q(&future_admin),
            cmp = q(&company),
            ocmp = q(&other_company),
            tpl = q(&template),
            own = q(&own_course),
            fgn = q(&foreign_course),
        ))
        .await?;

        if edition == "internal" {
            db.sql(&format!(
                "insert into private.company_premium_settings(organisation_id,enabled) values ({}, true), ({}, true)",
                q(&company),
                q(&other_company),
            ))
            .await?;
        }

        let run = |id: &str, statement: &str, opts: RunOpts| {
            let db = db.clone();
            let mut claims = Map::new();
            claims.insert("sub".to_owned(), json!(id));
            claims.insert("aal".to_owned(), json!(opts.aal));
            claims.insert("role".to_owned(), json!("authenticated"));
            if let Some(sid) = opts.session_id {
                claims.insert("session_id".to_owned(), json!(sid));
            }
            if let Some(Value::Object(meta)) = opts.metadata {
                for (k, v) in meta {
                    claims.insert(k, v);
                }
            }
            let claims_str = Value::Object(claims).to_string();
            let stmt = format!(
                "begin; set local role authenticated; set local request.method={};\n        set local request.path={}; set local request.jwt.claims={}; {statement}; commit;",
                q(opts.method),
                q(opts.path),
                q(&claims_str),
            );
            async move { db.sql(&stmt).await }
        };

        let gate = |id: &str, opts: RunOpts| run(id, "select public.require_portal_access()", opts);

        let settings_available = |id: &str, mut opts: RunOpts| {
            opts.path = "/rpc/authenticator_settings_available";
            let fut = run(
                id,
                "select public.require_portal_access(); select public.authenticator_settings_available()",
                opts,
            );
            async move { Ok::<String, QaError>(fut.await?.trim().to_owned()) }
        };

        let set_policy = |mode: &str| {
            let db = db.clone();
            let stmt = format!("select private.set_authenticator_policy({})", q(mode));
            async move { db.sql(&stmt).await }
        };

        gate(&admin, RunOpts::default()).await?;
        gate(&peer_admin, RunOpts::default()).await?;
        assert_eq!(settings_available(&admin, RunOpts::default()).await?, "f");
        assert_eq!(settings_available(&client, RunOpts::default()).await?, "f");

        let err = run(
            &admin,
            "select private.set_authenticator_policy('required')",
            RunOpts::default(),
        )
        .await
        .expect_err("expected 42501");
        assert!(err.matches("42501"), "expected 42501, got {err}");

        let err = db
            .sql("set role service_role; select private.set_authenticator_policy('required')")
            .await
            .expect_err("expected 42501");
        assert!(err.matches("42501"), "expected 42501, got {err}");

        let err = set_policy("unknown").await.expect_err("expected 22023");
        assert!(err.matches("22023"), "expected 22023, got {err}");

        let err = set_policy("required").await.expect_err("expected 55000");
        assert!(err.matches("55000"), "expected 55000, got {err}");

        assert_eq!(set_policy("enrolment").await?, "enrolment");
        assert_eq!(settings_available(&admin, RunOpts::default()).await?, "t");
        assert_eq!(
            settings_available(&peer_admin, RunOpts::default()).await?,
            "t"
        );
        assert_eq!(
            settings_available(&lecturer, RunOpts::default()).await?,
            "f"
        );

        db.sql(&format!(
            "\n      create table auth.mfa_factors (id uuid primary key, user_id uuid not null references auth.users(id),\n        factor_type text not null, status text not null);\n      create table auth.sessions (id uuid primary key, user_id uuid not null references auth.users(id),\n        aal text, factor_id uuid, not_after timestamptz);\n      insert into auth.mfa_factors values\n        ({af}, {adm}, 'totp', 'verified'), ({paf}, {padm}, 'totp', 'unverified'),\n        ({ff}, {lec}, 'totp', 'verified'),\n        ({apf}, {adm}, 'totp', 'unverified');\n      insert into auth.sessions values\n        ({asess}, {adm}, 'aal2', {af}, null),\n        ({s2}, {adm}, 'aal1', null, null),\n        ({psess}, {padm}, 'aal2', {paf}, null),\n        ({wsess}, {adm}, 'aal2', {ff}, null),\n        ({phsess}, {adm}, 'aal2', null, null),\n        ({pndsess}, {adm}, 'aal2', {apf}, null);\n      with phone as (insert into auth.mfa_factors values (gen_random_uuid(), {adm}, 'phone', 'verified') returning id)\n        update auth.sessions set factor_id = phone.id from phone where auth.sessions.id = {phsess};\n    ",
            af = q(&admin_factor),
            adm = q(&admin),
            paf = q(&peer_admin_factor),
            padm = q(&peer_admin),
            ff = q(&foreign_factor),
            lec = q(&lecturer),
            apf = q(&admin_pending_factor),
            asess = q(&admin_session),
            s2 = q(&second_admin_session),
            psess = q(&peer_admin_session),
            wsess = q(&wrong_factor_session),
            phsess = q(&phone_session),
            pndsess = q(&pending_session),
        ))
        .await?;

        let admin_proof = RunOpts {
            aal: "aal2",
            session_id: Some(admin_session.clone()),
            ..RunOpts::default()
        };
        let peer_admin_proof = RunOpts {
            aal: "aal2",
            session_id: Some(peer_admin_session.clone()),
            ..RunOpts::default()
        };

        let err = gate(
            &admin,
            RunOpts {
                session_id: Some(admin_session.clone()),
                ..RunOpts::default()
            },
        )
        .await
        .expect_err("expected PT412");
        assert!(
            err.matches("PT412: Authenticator verification required"),
            "expected PT412: Authenticator verification required, got {err}"
        );

        gate(&admin, admin_proof.clone()).await?;
        gate(&peer_admin, RunOpts::default()).await?;

        let err = set_policy("required").await.expect_err("expected 55000");
        assert!(err.matches("55000"), "expected 55000, got {err}");

        db.sql(&format!(
            "update auth.mfa_factors set status = 'verified' where id = {}",
            q(&peer_admin_factor),
        ))
        .await?;
        assert_eq!(set_policy("required").await?, "required");

        let err = gate(
            &peer_admin,
            RunOpts {
                session_id: Some(peer_admin_session.clone()),
                ..RunOpts::default()
            },
        )
        .await
        .expect_err("expected PT412");
        assert!(err.matches("PT412"), "expected PT412, got {err}");

        gate(&peer_admin, peer_admin_proof.clone()).await?;
        assert_eq!(settings_available(&admin, admin_proof.clone()).await?, "t");

        let invalid_claims = [
            RunOpts {
                aal: "aal2",
                ..RunOpts::default()
            },
            RunOpts {
                aal: "aal2",
                session_id: Some("invalid".to_owned()),
                ..RunOpts::default()
            },
            RunOpts {
                aal: "aal2",
                session_id: Some(second_admin_session.clone()),
                metadata: Some(json!({ "user_metadata": { "mfa_verified": true } })),
                ..RunOpts::default()
            },
            RunOpts {
                aal: "aal2",
                session_id: Some(peer_admin_session.clone()),
                ..RunOpts::default()
            },
            RunOpts {
                aal: "aal2",
                session_id: Some(wrong_factor_session.clone()),
                ..RunOpts::default()
            },
            RunOpts {
                aal: "aal2",
                session_id: Some(phone_session.clone()),
                ..RunOpts::default()
            },
            RunOpts {
                aal: "aal2",
                session_id: Some(pending_session.clone()),
                ..RunOpts::default()
            },
        ];
        for claims in invalid_claims {
            let err = gate(&admin, claims).await.expect_err("expected PT412");
            assert!(err.matches("PT412"), "expected PT412, got {err}");
        }

        assert_eq!(
            run(&admin, "select private.actor_active()", RunOpts::default()).await?,
            "f"
        );
        assert_eq!(
            run(
                &admin,
                "select count(*) from public.profiles where id = auth.uid()",
                RunOpts::default(),
            )
            .await?,
            "0"
        );
        assert_eq!(
            run(
                &admin,
                "select count(*) from public.profiles where id = auth.uid()",
                admin_proof.clone(),
            )
            .await?,
            "1"
        );

        gate(&lecturer, RunOpts::default()).await?;
        gate(&client, RunOpts::default()).await?;
        assert_eq!(
            run(
                &participant,
                "select private.participant_actor()",
                RunOpts::default(),
            )
            .await?,
            "t"
        );
        assert_eq!(
            run(&guest, "select private.guest_actor()", RunOpts::default()).await?,
            "t"
        );
        db.sql(
            "begin; set local role service_role; set local request.method='POST'; set local request.path='/rpc/finish_academy_account'; select public.require_portal_access(); commit;",
        )
        .await?;
        db.sql(
            "begin; set local role anon; set local request.method='GET'; set local request.path='/rpc/installation_capabilities'; select public.require_portal_access(); commit;",
        )
        .await?;

        let read_class = |who: &str, course: &str| {
            run(
                who,
                &format!(
                    "select public.require_portal_access(); select public.course_class_options({})",
                    q(course),
                ),
                RunOpts {
                    path: "/rpc/course_class_options",
                    ..RunOpts::default()
                },
            )
        };
        let own_class: Value = serde_json::from_str(&read_class(&client, &own_course).await?)?;
        assert_eq!(own_class["can_edit"], true);
        let err = read_class(&client, &foreign_course)
            .await
            .expect_err("expected 42501");
        assert!(err.matches("42501"), "expected 42501, got {err}");

        let err = db
            .sql(&format!(
                "insert into public.user_roles(user_id, role) values ({}, 'admin')",
                q(&future_admin),
            ))
            .await
            .expect_err("expected 55000");
        assert!(err.matches("55000"), "expected 55000, got {err}");

        db.sql(&format!(
            "insert into auth.mfa_factors values (gen_random_uuid(), {fadm}, 'totp', 'verified');\n      insert into public.user_roles(user_id, role) values ({fadm}, 'admin')",
            fadm = q(&future_admin),
        ))
        .await?;
        let err = gate(&future_admin, RunOpts::default())
            .await
            .expect_err("expected PT412");
        assert!(err.matches("PT412"), "expected PT412, got {err}");

        db.sql(&format!(
            "insert into private.account_password_setup(user_id) values ({})",
            q(&admin),
        ))
        .await?;
        for res in [
            gate(&admin, RunOpts::default()).await,
            gate(&admin, admin_proof.clone()).await,
        ] {
            let err = res.expect_err("expected PT428");
            assert!(err.matches("PT428"), "expected PT428, got {err}");
        }
        db.sql(&format!(
            "delete from private.account_password_setup where user_id = {}",
            q(&admin),
        ))
        .await?;

        db.sql(&format!(
            "update auth.sessions set not_after = now() - interval '1 second' where id = {}",
            q(&admin_session),
        ))
        .await?;
        let err = gate(&admin, admin_proof.clone())
            .await
            .expect_err("expected PT412");
        assert!(err.matches("PT412"), "expected PT412, got {err}");

        db.sql(&format!(
            "update auth.sessions set not_after = null, aal = 'aal1' where id = {}",
            q(&admin_session),
        ))
        .await?;
        let err = gate(&admin, admin_proof.clone())
            .await
            .expect_err("expected PT412");
        assert!(err.matches("PT412"), "expected PT412, got {err}");

        db.sql(&format!(
            "update auth.sessions set aal = 'aal2' where id = {}",
            q(&admin_session),
        ))
        .await?;
        gate(&admin, admin_proof.clone()).await?;

        db.sql(&format!(
            "delete from auth.mfa_factors where id = {}",
            q(&admin_factor),
        ))
        .await?;
        for res in [
            gate(&admin, admin_proof.clone()).await,
            gate(&admin, RunOpts::default()).await,
        ] {
            let err = res.expect_err("expected PT412");
            assert!(err.matches("PT412"), "expected PT412, got {err}");
        }
        gate(&peer_admin, peer_admin_proof.clone()).await?;

        let replacement_factor = random_uuid();
        let replacement_session = random_uuid();
        db.sql(&format!(
            "\n      insert into auth.mfa_factors values ({rf}, {adm}, 'totp', 'verified');\n      insert into auth.sessions values ({rs}, {adm}, 'aal2', {rf}, null);\n    ",
            rf = q(&replacement_factor),
            adm = q(&admin),
            rs = q(&replacement_session),
        ))
        .await?;
        gate(
            &admin,
            RunOpts {
                aal: "aal2",
                session_id: Some(replacement_session),
                ..RunOpts::default()
            },
        )
        .await?;
        let err = gate(&admin, admin_proof).await.expect_err("expected PT412");
        assert!(err.matches("PT412"), "expected PT412, got {err}");

        gate(&peer_admin, peer_admin_proof.clone()).await?;
        assert_eq!(
            db.sql("select mode from private.privileged_authenticator_policy where singleton")
                .await?,
            "required"
        );
        db.sql(&format!(
            "delete from auth.sessions where id = {}",
            q(&peer_admin_session),
        ))
        .await?;
        let err = gate(&peer_admin, peer_admin_proof)
            .await
            .expect_err("expected PT412");
        assert!(err.matches("PT412"), "expected PT412, got {err}");

        assert_eq!(set_policy("disabled").await?, "disabled");
        gate(&admin, RunOpts::default()).await?;
        assert_eq!(
            settings_available(&peer_admin, RunOpts::default()).await?,
            "f"
        );

        println!(
            "PASS {edition}: staged authenticator activation, current native assurance, administrator controls, password priority, actor and organisation boundaries"
        );
        Ok(())
    })
    .await
}

#[tokio::test]
async fn db_privileged_authenticator() {
    if !qa::require_portal_test_mode("db_privileged_authenticator") {
        return;
    }

    for edition in ["internal", "customer-self-hosted", "customer-managed"] {
        run_privileged_authenticator_edition(edition)
            .await
            .expect("db_privileged_authenticator failed");
    }
}
