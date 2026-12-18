//! Ported from `scripts/account-onboarding-db-tests.mjs`.
//! Verifies trusted password bootstrap, immutable provisional state,
//! Auth password transition, retired alias, and role gates.

use crate::qa;
use crate::qa::QaError;
use crate::qa::db::{q, with_default_test_database};
use crate::qa::util::random_uuid;

fn assert_rejected<T: std::fmt::Debug>(res: Result<T, QaError>, code: &str) {
    let err = res.expect_err(&format!("expected failure matching {code}"));
    assert!(err.matches(code), "expected {code}, got {err}");
}

#[tokio::test]
async fn db_account_onboarding() {
    if !qa::require_portal_test_mode("db_account_onboarding") {
        return;
    }

    with_default_test_database("account_onboarding", |db| async move {
        let invited = random_uuid();
        let temporary = random_uuid();
        let ordinary = random_uuid();
        let alias = "member-3aed90a1ca2b4fef901c6a32";
        let provisional_hash = "fixture-only initial hash";
        let personal_hash = "fixture-only new hash";

        db.sql(&format!(
            "
    alter table auth.users add column invited_at timestamptz,
      add column raw_user_meta_data jsonb,
      add column raw_app_meta_data jsonb,
      add column encrypted_password text;
    insert into auth.users(id, email, email_confirmed_at, raw_user_meta_data) values
      ({inv}, 'new@example.invalid', null, jsonb_build_object('portal_invitation_username', {al}));
    update auth.users set invited_at=now() where id={inv};
    update auth.users set encrypted_password={prov} where id={inv};
    update auth.users set email_confirmed_at=now() where id={inv};
    insert into auth.users(id, email, email_confirmed_at, raw_app_meta_data, encrypted_password) values
      ({tmp}, 'temporary@example.invalid', now(), '{{\"portal_temporary_password\":true}}', {prov});
    insert into auth.users(id, email, email_confirmed_at, encrypted_password, raw_user_meta_data) values
      ({ord}, 'existing@example.invalid', now(), {pers}, '{{\"portal_temporary_password\":true}}');
    insert into public.user_roles(user_id,role) values
      ({inv}, 'participant'), ({tmp}, 'lecturer'), ({ord}, 'lecturer');
  ",
            inv = q(&invited),
            al = q(alias),
            prov = q(provisional_hash),
            tmp = q(&temporary),
            ord = q(&ordinary),
            pers = q(personal_hash),
        ))
        .await?;

        assert_eq!(
            db.sql(&format!(
                "select username from private.user_login_aliases where user_id={}",
                q(&invited),
            ))
            .await?,
            ""
        );
        assert_eq!(
            db.actor(&ordinary, "select public.portal_access()").await?,
            "t"
        );
        db.sql("begin; set local role service_role; select public.require_portal_access(); rollback;")
            .await?;

        for id in [&invited, &temporary] {
            assert_eq!(
                db.actor(id, "select private.own_password_setup_required()")
                    .await?,
                "t"
            );
            assert_eq!(db.actor(id, "select public.portal_access()").await?, "f");
            assert_rejected(
                db.actor(id, "select public.require_portal_access()").await,
                "PT428",
            );
        }

        db.sql(&format!(
            "update auth.users set raw_user_meta_data = '{{\"portal_temporary_password\":false,\"portal_invitation_username\":\"user-input\"}}'
    where id={}",
            q(&invited),
        ))
        .await?;
        db.sql(&format!(
            "update auth.users set encrypted_password={} where id={}",
            q(provisional_hash),
            q(&temporary),
        ))
        .await?;
        assert_rejected(
            db.actor(&invited, "select public.require_portal_access()")
                .await,
            "PT428",
        );
        assert_rejected(
            db.actor(&temporary, "select public.require_portal_access()")
                .await,
            "PT428",
        );

        db.sql(&format!(
            "update auth.users set encrypted_password={} where id in ({},{})",
            q(personal_hash),
            q(&invited),
            q(&temporary),
        ))
        .await?;
        assert_eq!(
            db.actor(&invited, "select private.own_password_setup_required()")
                .await?,
            "f"
        );
        assert_eq!(
            db.actor(&temporary, "select public.portal_access()")
                .await?,
            "t"
        );
        assert_eq!(
            db.sql(&format!(
                "select username from private.user_login_aliases where user_id={}",
                q(&invited),
            ))
            .await?,
            ""
        );

        println!(
            "PASS trusted password bootstrap, immutable provisional state, Auth password transition, retired alias and role gates"
        );
        Ok(())
    })
    .await
    .expect("db_account_onboarding failed");
}
