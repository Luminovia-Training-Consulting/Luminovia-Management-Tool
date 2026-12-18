//! Ported from `scripts/username-auth-db-tests.mjs`.
//! Verifies that upgraded installations keep their identities, expose no
//! retired account alias operations, and retain bounded login throttling.

use crate::qa::QaError;
use crate::qa::db::{q, with_default_test_database};
use crate::qa::require_portal_test_mode;
use crate::qa::util::random_uuid;

fn assert_rejects_code<T: std::fmt::Debug>(res: Result<T, QaError>, code: &str) {
    let err = res.expect_err("expected SQL/RPC rejection");
    assert!(
        err.matches(code),
        "expected error matching '{code}', got: {err}"
    );
}

#[tokio::test]
async fn db_username_auth() {
    if !require_portal_test_mode("db_username_auth") {
        return;
    }

    with_default_test_database("retired_account_alias", |db| async move {
        let user = random_uuid();
        let other = random_uuid();

        db.sql(&format!(
            "insert into auth.users(id,email,email_confirmed_at) values
      ({user_q},'course@example.invalid',now()),
      ({other_q},'other@example.invalid',now());
      insert into public.user_roles(user_id,role) values
        ({user_q},'lecturer'),({other_q},'participant');
      insert into private.user_login_aliases(user_id,username) values({user_q},'legacy.lecturer');",
            user_q = q(&user),
            other_q = q(&other),
        ))
        .await?;

        for signature in [
            "public.account_username()",
            "public.save_account_username(text,integer)",
            "public.academy_save_username(text,integer)",
            "public.login_email_for_alias(text)",
        ] {
            assert_eq!(
                db.sql(&format!("select to_regprocedure({}) is null", q(signature)))
                    .await?,
                "t"
            );
        }

        assert_rejects_code(
            db.actor(
                &user,
                "select private.save_account_username('blocked.alias',1)",
            )
            .await,
            "42501",
        );

        assert_eq!(
            db.sql(
                "select has_function_privilege('service_role','private.login_email_for_alias(text)','execute')",
            )
            .await?,
            "f"
        );

        let profile = db
            .actor_json(
                &user,
                "select public.save_account_profile('{\"display_name\":\"Display Name\"}'::jsonb);",
            )
            .await?;
        assert_eq!(profile["profile"]["display_name"], "Display Name");
        assert_eq!(profile["profile"]["email"], "course@example.invalid");

        assert_rejects_code(
            db.actor(
                &user,
                "select public.save_account_profile('{\"username\":\"new.alias\"}'::jsonb);",
            )
            .await,
            "22023",
        );

        assert_eq!(
            db.actor(
                &other,
                "set local request.path='/rpc/save_profile_display_name';
        select public.require_portal_access();
        select public.save_profile_display_name('  Participant Name  ');",
            )
            .await?,
            "Participant Name"
        );

        assert_eq!(
            db.sql(&format!(
                "select display_name from public.profiles where id={}",
                q(&user),
            ))
            .await?,
            "Display Name"
        );

        assert_rejects_code(
            db.actor(&other, "select public.save_profile_display_name(null)")
                .await,
            "22023",
        );

        assert_eq!(
            db.sql("select public.reserve_login_attempt(repeat('a',64))")
                .await?,
            "t"
        );
        for _ in 1..10 {
            db.sql("select public.reserve_login_attempt(repeat('a',64))")
                .await?;
        }
        assert_eq!(
            db.sql("select public.reserve_login_attempt(repeat('a',64))")
                .await?,
            "f"
        );
        println!("PASS retired username operations, own display name and retained login throttling");

        db.sql(
            "insert into private.login_attempt_budget(identifier_hash,window_start,attempts)
        select lpad(to_hex(i),64,'0'), now()-interval '2 hours', 1 from generate_series(1,5001) i;
        insert into private.login_attempt_budget(identifier_hash,window_start,attempts)
        values (repeat('b',64), now()-interval '30 minutes', 1);",
        )
        .await?;

        assert_eq!(
            db.sql("select private.prune_login_attempt_budget()")
                .await?,
            "5000"
        );
        assert_eq!(
            db.sql("select public.reserve_login_attempt(repeat('a',64))")
                .await?,
            "f"
        );
        assert_eq!(
            db.sql("select private.prune_login_attempt_budget()")
                .await?,
            "1"
        );
        assert_eq!(
            db.sql("select count(*) from private.login_attempt_budget")
                .await?,
            "2"
        );
        assert_eq!(
            db.sql(
                "select count(*) from unnest(array['anon','authenticated','service_role']) role_name
        where has_function_privilege(role_name,'private.prune_login_attempt_budget()','execute')
           or has_function_privilege(role_name,'private.ensure_login_attempt_retention_schedule()','execute')",
            )
            .await?,
            "0"
        );
        println!(
            "PASS bounded cleanup removes aged login counters and preserves current quotas and role boundaries"
        );

        Ok(())
    })
    .await
    .expect("db_username_auth failed");
}
