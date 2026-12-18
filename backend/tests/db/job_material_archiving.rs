//! Ported from `scripts/job-material-archiving-db-tests.mjs`.
//! Job attachment removal retains versions and enforces current document and job rights.

use serde_json::Value;

use crate::qa;
use crate::qa::QaError;
use crate::qa::db::{TestDatabase, q, with_default_test_database};
use crate::qa::util::random_uuid;

async fn reserve_document(
    db: &TestDatabase,
    creator: &str,
    scope: &str,
    job_id: Option<&str>,
) -> Result<Value, QaError> {
    let job_arg = job_id.map_or_else(|| "null".to_owned(), q);
    db.actor_json(
        creator,
        &format!(
            "select public.reserve_document(\n          'Fictional handout.txt', 'text/plain', 32, {}, 'material',\n          null, {job_arg}, {}, null, null\n        )",
            q(scope),
            q(&random_uuid()),
        ),
    )
    .await
}

async fn edit_document(
    db: &TestDatabase,
    user: &str,
    document_id: &str,
    archive: &str,
    name: &str,
) -> Result<String, QaError> {
    db.actor(
        user,
        &format!(
            "select public.rename_document(\n        {}, {}, {archive}\n      )",
            q(document_id),
            q(name),
        ),
    )
    .await
}

async fn can_read_document(
    db: &TestDatabase,
    user: &str,
    document_id: &str,
) -> Result<String, QaError> {
    db.actor(
        user,
        &format!("select private.can_access_document({})", q(document_id)),
    )
    .await
}

fn assert_err_42501<T: std::fmt::Debug>(res: Result<T, QaError>) {
    let err = res.expect_err("expected 42501 error");
    assert!(err.matches("42501"), "expected 42501, got: {err}");
}

#[tokio::test]
async fn db_job_material_archiving() {
    if !qa::require_portal_test_mode("db_job_material_archiving") {
        return;
    }

    with_default_test_database("job_material_archive", |db| async move {
        let creator = random_uuid();
        let manager = random_uuid();
        let lecturer = random_uuid();
        let company = random_uuid();
        let job = random_uuid();
        let other_job = random_uuid();
        let claim = random_uuid();

        let users_values = [&creator, &manager, &lecturer, &company]
            .into_iter()
            .map(|user| format!("({}, {})", q(user), q(&format!("{user}@example.invalid"))))
            .collect::<Vec<_>>()
            .join(",");

        db.sql(&format!(
            "\n    insert into auth.users(id, email) values\n      {users_values};\n    insert into public.user_roles(user_id, role) values\n      ({}, 'admin'), ({}, 'management'),\n      ({}, 'lecturer'), ({}, 'client');\n    insert into public.jobs (\n      id, title, customer_name, delivery_type, status, amount, total_amount,\n      currency, rate_unit, terms, created_by\n    )\n    select id, 'Fictional teaching offer', 'Fictional Academy', 'onsite',\n      'published', 100, 100, 'EUR', 'fixed_total', 'Fictional terms', {}\n    from unnest(array[{}::uuid, {}::uuid]) ids(id);\n  ",
            q(&creator),
            q(&manager),
            q(&lecturer),
            q(&company),
            q(&creator),
            q(&job),
            q(&other_job),
        ))
        .await?;

        let before = reserve_document(&db, &creator, "job_before", Some(&job)).await?;
        let after = reserve_document(&db, &creator, "job_after", Some(&job)).await?;
        let unrelated_offer =
            reserve_document(&db, &creator, "job_before", Some(&other_job)).await?;
        let unrelated_after =
            reserve_document(&db, &creator, "job_after", Some(&other_job)).await?;
        let personal = reserve_document(&db, &creator, "personal", None).await?;

        let before_id = before["document_id"]
            .as_str()
            .expect("before document_id")
            .to_owned();
        let after_id = after["document_id"]
            .as_str()
            .expect("after document_id")
            .to_owned();
        let unrelated_offer_id = unrelated_offer["document_id"]
            .as_str()
            .expect("unrelated_offer document_id")
            .to_owned();
        let unrelated_after_id = unrelated_after["document_id"]
            .as_str()
            .expect("unrelated_after document_id")
            .to_owned();
        let personal_id = personal["document_id"]
            .as_str()
            .expect("personal document_id")
            .to_owned();

        assert_eq!(can_read_document(&db, &lecturer, &before_id).await?, "t");
        assert_eq!(can_read_document(&db, &lecturer, &after_id).await?, "f");

        // A confirmed takeover unlocks after-claim materials for that lecturer while
        // preserving the pre-takeover boundary on every other offer.
        db.sql(&format!(
            "\n    insert into public.job_claims(\n      id, job_id, lecturer_id, status, idempotency_key, amount, total_amount,\n      currency, rate_unit, terms, terms_version\n    ) values (\n      {}, {}, {}, 'confirmed', {},\n      100, 100, 'EUR', 'fixed_total', 'Fictional accepted terms', 1\n    );\n  ",
            q(&claim),
            q(&job),
            q(&lecturer),
            q(&random_uuid()),
        ))
        .await?;

        assert_eq!(can_read_document(&db, &lecturer, &after_id).await?, "t");
        assert_eq!(
            can_read_document(&db, &lecturer, &unrelated_offer_id).await?,
            "t"
        );
        assert_eq!(
            can_read_document(&db, &lecturer, &unrelated_after_id).await?,
            "f"
        );

        assert_err_42501(
            edit_document(&db, &lecturer, &before_id, "true", "Different name.txt").await,
        );
        assert_err_42501(
            edit_document(&db, &company, &before_id, "true", "Different name.txt").await,
        );
        assert_err_42501(
            edit_document(&db, &manager, &personal_id, "true", "Different name.txt").await,
        );
        assert_err_42501(
            edit_document(&db, &manager, &before_id, "false", "Different name.txt").await,
        );
        assert_err_42501(
            edit_document(&db, &manager, &before_id, "null", "Different name.txt").await,
        );

        for file in [&before, &after] {
            let doc_id = file["document_id"]
                .as_str()
                .expect("file document_id");
            let version_id = file["version_id"]
                .as_str()
                .expect("file version_id");
            edit_document(&db, &manager, doc_id, "true", "Different name.txt").await?;
            assert_eq!(
                db.sql(&format!(
                    "select original_name, deleted_at is not null\n        from public.documents where id = {}",
                    q(doc_id)
                ))
                .await?,
                "Fictional handout.txt|t"
            );
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from public.document_versions where id = {}",
                    q(version_id)
                ))
                .await?,
                "1"
            );
            assert_eq!(can_read_document(&db, &lecturer, doc_id).await?, "f");
            assert_eq!(can_read_document(&db, &manager, doc_id).await?, "f");
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from public.audit_events\n        where action = 'document.deleted' and resource_id = {}\n          and actor_id = {}",
                    q(doc_id),
                    q(&manager)
                ))
                .await?,
                "1"
            );
        }

        assert_eq!(
            can_read_document(&db, &lecturer, &unrelated_offer_id).await?,
            "t"
        );
        edit_document(&db, &creator, &personal_id, "false", "Updated handout.txt").await?;
        assert_eq!(
            db.sql(&format!(
                "select original_name from public.documents where id = {}",
                q(&personal_id)
            ))
            .await?,
            "Updated handout.txt"
        );

        println!(
            "PASS authorised job attachment archive, audit, retained versions and personal isolation"
        );
        Ok(())
    })
    .await
    .expect("db_job_material_archiving failed");
}
