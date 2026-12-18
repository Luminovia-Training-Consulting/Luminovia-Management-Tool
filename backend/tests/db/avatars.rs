//! Ported from `scripts/avatars-db-tests.mjs`.
//! PostgreSQL regression groups for avatar file validation and current viewing permissions.
//! Real migrations define the contract; controlled role/permission claims exercise it independently of the UI.

use std::future::Future;

use serde_json::Value;

use crate::qa;
use crate::qa::db::{TestDatabase, q, with_default_test_database};
use crate::qa::util::{QaError, random_uuid};

struct ImageFixture {
    document_id: String,
    version_id: String,
}

async fn rpc(
    db: &TestDatabase,
    who: &str,
    name: &str,
    args: &[Option<&str>],
    aal: &str,
) -> Result<Option<Value>, QaError> {
    let formatted_args = args
        .iter()
        .map(|arg| match arg {
            None => "null".to_owned(),
            Some(v) => q(v),
        })
        .collect::<Vec<_>>()
        .join(",");
    let result = db
        .actor_with_aal(who, aal, &format!("select public.{name}({formatted_args})"))
        .await?;
    if result.is_empty() {
        Ok(None)
    } else {
        Ok(Some(serde_json::from_str(&result)?))
    }
}

async fn image(
    db: &TestDatabase,
    who: &str,
    kind: &str,
    status: &str,
) -> Result<ImageFixture, QaError> {
    let r = db
        .actor_json(
            who,
            &format!(
                "select public.reserve_document('avatar.png','image/png',200,'personal',{},null,null,'{}')",
                q(kind),
                random_uuid()
            ),
        )
        .await?;
    let version_id = r["version_id"]
        .as_str()
        .ok_or_else(|| QaError::new("reserve_document missing version_id"))?
        .to_owned();
    let document_id = r["document_id"]
        .as_str()
        .ok_or_else(|| QaError::new("reserve_document missing document_id"))?
        .to_owned();
    db.sql(&format!(
        "update public.document_versions
             set status={st},
                 sha256=repeat('a', 64),
                 scanner_version='Fictional SQL metadata fixture'
             where id = '{ver}';
            update public.documents
            set status={st}
            where id = '{doc}'",
        st = q(status),
        ver = version_id,
        doc = document_id,
    ))
    .await?;
    Ok(ImageFixture {
        document_id,
        version_id,
    })
}

async fn check<F, Fut>(name: &str, count: &mut usize, run: F) -> Result<(), QaError>
where
    F: FnOnce() -> Fut,
    Fut: Future<Output = Result<(), QaError>>,
{
    run().await?;
    *count += 1;
    println!("PASS {name}");
    Ok(())
}

fn assert_rejects_with(res: Result<impl std::fmt::Debug, QaError>, pattern: &str) {
    let err = res.expect_err("expected query/RPC rejection");
    assert!(
        err.matches(pattern),
        "expected error matching '{pattern}', got: {err}"
    );
}

#[tokio::test]
async fn db_avatars() {
    if !qa::require_portal_test_mode("db_avatars") {
        return;
    }

    with_default_test_database("avatars_test", |db| async move {
        let teacher = random_uuid();
        let peer = random_uuid();
        let admin = random_uuid();
        let learner = random_uuid();
        let client = random_uuid();
        let outsider = random_uuid();
        let org = random_uuid();
        let template = random_uuid();
        let run = random_uuid();
        let job = random_uuid();
        let claim = random_uuid();

        let mut count = 0_usize;

        let users_values = [&teacher, &peer, &admin, &learner, &client, &outsider]
            .iter()
            .map(|id| format!("('{id}','{id}@example.invalid')"))
            .collect::<Vec<_>>()
            .join(",");
        db.sql(&format!(
            "insert into auth.users(id, email)
         values {users_values};
        insert into public.user_roles(user_id, role)
        values ('{teacher}', 'lecturer'),
               ('{peer}', 'lecturer'),
               ('{admin}', 'admin'),
               ('{learner}', 'participant'),
               ('{client}', 'client'),
               ('{outsider}', 'participant');"
        ))
        .await?;

        check(
            "Separate accounts begin without a selected image; selection rows are not directly writable",
            &mut count,
            || async {
                assert_eq!(
                    rpc(&db, &teacher, "profile_avatar", &[Some(&teacher)], "aal1").await?,
                    None
                );
                assert_rejects_with(
                    db.actor(
                        &teacher,
                        &format!(
                            "insert into public.profile_avatars(user_id, document_version_id)
                     values ('{teacher}', '{}')",
                            random_uuid()
                        ),
                    )
                    .await,
                    "permission denied",
                );
                Ok(())
            },
        )
        .await?;

        check(
            "Avatar metadata rejects ordinary files, oversized PNGs and nonpersonal scopes at the database boundary",
            &mut count,
            || async {
                let below_limit = db
                    .actor_json(
                        &teacher,
                        &format!(
                            "select public.reserve_document('small.png','image/png',999999,'personal','avatar',null,null,'{}')",
                            random_uuid()
                        ),
                    )
                    .await?;
                assert!(
                    below_limit["version_id"]
                        .as_str()
                        .is_some_and(|v| !v.is_empty()),
                    "expected version_id on belowLimit reservation"
                );
                for (mime, size) in [
                    ("application/pdf", 100),
                    ("image/png", 1_000_000),
                    ("image/png", 2_097_153),
                ] {
                    assert_rejects_with(
                        db.actor(
                            &teacher,
                            &format!(
                                "select public.reserve_document('avatar.png',{},{size},'personal','avatar',null,null,'{}')",
                                q(mime),
                                random_uuid()
                            ),
                        )
                        .await,
                        "Invalid avatar metadata",
                    );
                }
                assert_rejects_with(
                    db.actor(
                        &teacher,
                        &format!(
                            "select public.reserve_document('avatar.png','image/png',200,'personal','avatar',null,null,'{}',null,'{peer}')",
                            random_uuid()
                        ),
                    )
                    .await,
                    "Subject upload permission",
                );
                Ok(())
            },
        )
        .await?;

        let clean = image(&db, &teacher, "avatar", "clean").await?;
        let pending = image(&db, &teacher, "avatar", "quarantined").await?;
        let material = image(&db, &teacher, "material", "clean").await?;
        let foreign = image(&db, &peer, "avatar", "clean").await?;

        check(
            "Only an owned, clean avatar version can be selected; peers and unrelated clean images cannot be substituted",
            &mut count,
            || async {
                for candidate in [&pending, &material, &foreign] {
                    assert_rejects_with(
                        rpc(
                            &db,
                            &teacher,
                            "set_profile_avatar",
                            &[Some(&candidate.version_id)],
                            "aal1",
                        )
                        .await,
                        "Own clean avatar version",
                    );
                }
                let result = rpc(
                    &db,
                    &teacher,
                    "set_profile_avatar",
                    &[Some(&clean.version_id)],
                    "aal1",
                )
                .await?
                .expect("set_profile_avatar result");
                assert_eq!(result["version_id"], clean.version_id);
                let mut keys: Vec<&str> = result
                    .as_object()
                    .expect("result object")
                    .keys()
                    .map(String::as_str)
                    .collect();
                keys.sort_unstable();
                assert_eq!(keys, vec!["updated_at", "version_id"]);
                Ok(())
            },
        )
        .await?;

        check(
            "Permitted staff see only the selected reference while personal document/version metadata stays private even to admin",
            &mut count,
            || async {
                assert_eq!(
                    rpc(&db, &peer, "profile_avatar", &[Some(&teacher)], "aal1")
                        .await?
                        .expect("peer profile_avatar")["version_id"],
                    clean.version_id
                );
                assert_eq!(
                    rpc(&db, &admin, "profile_avatar", &[Some(&teacher)], "aal1")
                        .await?
                        .expect("admin profile_avatar")["version_id"],
                    clean.version_id
                );
                for who in [&peer, &admin] {
                    assert_eq!(
                        db.actor_with_aal(
                            who,
                            "aal1",
                            &format!(
                                "select count(*)
                         from public.documents
                         where id = '{}'",
                                clean.document_id
                            ),
                        )
                        .await?,
                        "0"
                    );
                    assert_eq!(
                        db.actor_with_aal(
                            who,
                            "aal1",
                            &format!(
                                "select count(*)
                         from public.document_versions
                         where id = '{}'",
                                clean.version_id
                            ),
                        )
                        .await?,
                        "0"
                    );
                    assert_eq!(
                        db.actor_with_aal(
                            who,
                            "aal1",
                            &format!(
                                "select count(*)
                         from public.profile_avatars
                         where user_id = '{teacher}'"
                            ),
                        )
                        .await?,
                        "0"
                    );
                }
                Ok(())
            },
        )
        .await?;

        check(
            "Replacing an underlying document cannot displace the selected immutable clean version before a new selection",
            &mut count,
            || async {
                let replacement = db
                    .actor_json(
                        &teacher,
                        &format!(
                            "select public.reserve_document('avatar-next.png','image/png',200,'personal','avatar',null,null,'{}','{}')",
                            random_uuid(),
                            clean.document_id
                        ),
                    )
                    .await?;
                assert_eq!(
                    rpc(&db, &peer, "profile_avatar", &[Some(&teacher)], "aal1")
                        .await?
                        .expect("peer profile_avatar")["version_id"],
                    clean.version_id
                );
                assert_rejects_with(
                    rpc(
                        &db,
                        &teacher,
                        "set_profile_avatar",
                        &[replacement["version_id"].as_str()],
                        "aal1",
                    )
                    .await,
                    "Own clean avatar version",
                );
                assert_eq!(
                    rpc(&db, &peer, "profile_avatar", &[Some(&teacher)], "aal1")
                        .await?
                        .expect("peer profile_avatar")["version_id"],
                    clean.version_id
                );
                Ok(())
            },
        )
        .await?;

        check(
            "Selection retry is idempotent; removal hides the image without deleting retained personal bytes",
            &mut count,
            || async {
                let before = db
                    .sql(&format!(
                        "select count(*)
                 from public.audit_events
                 where actor_id = '{teacher}' and action ='profile.avatar_selected'"
                    ))
                    .await?;
                rpc(
                    &db,
                    &teacher,
                    "set_profile_avatar",
                    &[Some(&clean.version_id)],
                    "aal1",
                )
                .await?;
                assert_eq!(
                    db.sql(&format!(
                        "select count(*)
                     from public.audit_events
                     where actor_id = '{teacher}' and action ='profile.avatar_selected'"
                    ))
                    .await?,
                    before
                );
                rpc(&db, &teacher, "set_profile_avatar", &[None], "aal1").await?;
                assert_eq!(
                    rpc(&db, &peer, "profile_avatar", &[Some(&teacher)], "aal1").await?,
                    None
                );
                assert_eq!(
                    db.actor(
                        &teacher,
                        &format!(
                            "select count(*)
                     from public.document_versions
                     where id = '{}'",
                            clean.version_id
                        ),
                    )
                    .await?,
                    "1"
                );
                rpc(
                    &db,
                    &teacher,
                    "set_profile_avatar",
                    &[Some(&clean.version_id)],
                    "aal1",
                )
                .await?;
                Ok(())
            },
        )
        .await?;

        db.sql(&format!(
            "insert into public.organisations(id, name)
         values ('{org}', 'Fictional Avatar Academy');
        insert into public.course_templates(id, title)
        values ('{template}', 'Fictional Avatar Course');
        insert into public.course_runs(id, template_id, organisation_id)
        values ('{run}', '{template}', '{org}');
        insert into public.course_sessions(course_run_id, starts_at, ends_at)
        values ('{run}', now() - interval '2 day', now() - interval '1 day');
        insert into public.jobs(id, course_run_id, title, customer_name, delivery_type, time_zone, status, amount, currency, rate_unit, total_amount, terms)
        values ('{job}', '{run}', 'Fictional Avatar Course', 'Fictional Avatar Academy', 'online', 'Europe/Berlin', 'filled', 100, 'EUR', 'fixed_total', 100, 'Fictional terms');
        insert into public.job_claims(id, job_id, lecturer_id, idempotency_key, amount, currency, rate_unit, total_amount, terms, terms_version)
        values ('{claim}', '{job}', '{teacher}', '{}', 100, 'EUR', 'fixed_total', 100, 'Fictional terms', 1);
        insert into public.client_organisation_memberships(user_id, organisation_id)
        values ('{client}', '{org}');",
            random_uuid()
        ))
        .await?;
        db.actor(
            &admin,
            &format!(
                "select public.set_company_premium({},true,0,{})",
                q(&org),
                q(&random_uuid())
            ),
        )
        .await?;
        let learner_id = db
            .sql(&format!(
                "update auth.users set email_confirmed_at=now() where id={};
         select luminovia_user_id from public.profiles where id={};",
                q(&learner),
                q(&learner)
            ))
            .await?;
        rpc(
            &db,
            &admin,
            "request_company_participant_link",
            &[Some(&org), Some(&learner_id), Some(&random_uuid())],
            "aal1",
        )
        .await?;
        db.actor(
            &learner,
            &format!(
                "select public.accept_company_participant_invitation({},1,{})",
                q(&org),
                q(&random_uuid())
            ),
        )
        .await?;
        rpc(
            &db,
            &admin,
            "manage_course_enrolment",
            &[Some(&run), Some(&learner), Some("completed")],
            "aal1",
        )
        .await?;

        check(
            "Clients and learners may read an actual assigned lecturer avatar, never unrelated profiles or people",
            &mut count,
            || async {
                assert_eq!(
                    rpc(&db, &client, "profile_avatar", &[Some(&teacher)], "aal1")
                        .await?
                        .expect("client profile_avatar")["version_id"],
                    clean.version_id
                );
                assert_rejects_with(
                    rpc(&db, &client, "profile_avatar", &[Some(&peer)], "aal1").await,
                    "Profile access denied",
                );
                assert_rejects_with(
                    rpc(&db, &learner, "profile_avatar", &[Some(&teacher)], "aal1").await,
                    "Profile access denied",
                );
                assert_rejects_with(
                    rpc(&db, &outsider, "profile_avatar", &[Some(&teacher)], "aal1").await,
                    "Profile access denied",
                );
                Ok(())
            },
        )
        .await?;

        check(
            "Current organisation/enrolment revocation immediately denies the same avatar reference",
            &mut count,
            || async {
                rpc(
                    &db,
                    &admin,
                    "manage_client_organisation",
                    &[Some(&client), Some(&org), Some("true")],
                    "aal1",
                )
                .await?;
                rpc(
                    &db,
                    &admin,
                    "manage_course_enrolment",
                    &[Some(&run), Some(&learner), Some("removed")],
                    "aal1",
                )
                .await?;
                for who in [&client, &learner] {
                    assert_rejects_with(
                        rpc(&db, who, "profile_avatar", &[Some(&teacher)], "aal1").await,
                        "Profile access denied",
                    );
                }
                Ok(())
            },
        )
        .await?;

        check(
            "Archived selected images disappear and cannot be selected again",
            &mut count,
            || async {
                db.actor(
                    &teacher,
                    &format!(
                        "select public.rename_document('{}','avatar.png',true)",
                        clean.document_id
                    ),
                )
                .await?;
                assert_eq!(
                    rpc(&db, &peer, "profile_avatar", &[Some(&teacher)], "aal1").await?,
                    None
                );
                assert_rejects_with(
                    rpc(
                        &db,
                        &teacher,
                        "set_profile_avatar",
                        &[Some(&clean.version_id)],
                        "aal1",
                    )
                    .await,
                    "Own clean avatar version",
                );
                Ok(())
            },
        )
        .await?;

        check(
            "Suspension and anonymous calls cannot read or select avatars",
            &mut count,
            || async {
                rpc(
                    &db,
                    &peer,
                    "set_profile_avatar",
                    &[Some(&foreign.version_id)],
                    "aal1",
                )
                .await?;
                db.sql(&format!(
                    "update public.profiles
                       set active= false
                       where id = '{peer}'"
                ))
                .await?;
                assert_rejects_with(
                    rpc(&db, &peer, "set_profile_avatar", &[None], "aal1").await,
                    "Active login required",
                );
                assert_rejects_with(
                    rpc(&db, &teacher, "profile_avatar", &[Some(&peer)], "aal1").await,
                    "Profile access denied",
                );
                assert_rejects_with(
                    db.sql(&format!("set role anon;select public.profile_avatar('{teacher}')"))
                        .await,
                    "permission denied",
                );
                Ok(())
            },
        )
        .await?;

        println!(
            "\n{count} avatar PostgreSQL checks passed (actual uploaded and format-validated bytes belong to the separate API/browser suites)."
        );
        Ok(())
    })
    .await
    .expect("db_avatars failed");
}
