//! Ported from `scripts/wiki-course-templates-db-tests.mjs`.
//! Exercise revision-bound wiki course-template references against disposable PostgreSQL,
//! including live template permissions, draft CAS, immutable publication and deletion scope.

use serde_json::{Value, json};

use crate::qa;
use crate::qa::QaError;
use crate::qa::contracts::ContractValidator;
use crate::qa::db::{TestDatabase, q, with_default_test_database};
use crate::qa::takeover::takeover_company_fixture;
use crate::qa::util::random_uuid;

fn assert_err_matches<T: std::fmt::Debug>(res: Result<T, QaError>, pattern: &str) {
    let err = res.expect_err(&format!("expected failure matching {pattern}"));
    assert!(err.matches(pattern), "expected {pattern}, got {err}");
}

fn template_ids(val: &Value) -> Vec<&str> {
    val.as_array()
        .expect("expected array from wiki_course_templates")
        .iter()
        .map(|item| {
            item["template_id"]
                .as_str()
                .expect("expected string template_id")
        })
        .collect()
}

async fn save_wiki_page(
    db: &TestDatabase,
    who: &str,
    id: Option<&str>,
    version: Option<i64>,
    status: &str,
    category: &str,
    content: &str,
) -> Result<Value, QaError> {
    let id_sql = match id {
        Some(v) => q(v),
        None => "null".to_owned(),
    };
    let ver_sql = match version {
        Some(v) => v.to_string(),
        None => "null".to_owned(),
    };
    db.actor_json(
        who,
        &format!(
            "select public.save_wiki_page({id_sql},'Fictional article','de',{},{content}::jsonb,{},{ver_sql})",
            q(category),
            q(status),
        ),
    )
    .await
}

async fn list_wiki_templates(db: &TestDatabase, who: &str, page: &str) -> Result<Value, QaError> {
    let val = db
        .actor_json(
            who,
            &format!("select public.wiki_course_templates({})", q(page)),
        )
        .await?;
    ContractValidator::portal().validate_rpc_response("wiki_course_templates", 200, &val)?;
    Ok(val)
}

async fn scoped_list_wiki_templates(
    db: &TestDatabase,
    who: &str,
    page: &str,
    company: Option<&str>,
) -> Result<Value, QaError> {
    let company_sql = match company {
        Some(c) => q(c),
        None => "null".to_owned(),
    };
    let val = db
        .actor_json(
            who,
            &format!(
                "select public.wiki_course_templates({},{company_sql})",
                q(page)
            ),
        )
        .await?;
    ContractValidator::portal().validate_rpc_response("wiki_course_templates", 200, &val)?;
    Ok(val)
}

#[tokio::test]
async fn db_wiki_course_templates() {
    if !qa::require_portal_test_mode("db_wiki_course_templates") {
        return;
    }

    with_default_test_database("wiki_course_templates", |db| async move {
        let author = random_uuid();
        let reader = random_uuid();
        let manager = random_uuid();
        let denied = random_uuid();
        let template = random_uuid();
        let run = random_uuid();
        let author_offer = random_uuid();
        let reader_offer = random_uuid();
        let private_template = random_uuid();

        // The shared run gives each teacher their own confirmed assignment. Cancelling
        // the reader later removes only that account's link to the template.
        let job_values = [author_offer.as_str(), reader_offer.as_str()]
            .iter()
            .map(|offer| {
                format!(
                    "({},{},'Fictional teaching offer','Fictional company','online','filled',100,100,'EUR','fixed_total','Fictional terms')",
                    q(offer),
                    q(&run),
                )
            })
            .collect::<Vec<_>>()
            .join(",");
        let claim_values = [
            (author_offer.as_str(), author.as_str()),
            (reader_offer.as_str(), reader.as_str()),
        ]
        .iter()
        .map(|(offer, lecturer)| {
            format!(
                "({},{},{},'confirmed',100,100,'EUR','fixed_total','Fictional terms',1)",
                q(offer),
                q(lecturer),
                q(&random_uuid()),
            )
        })
        .collect::<Vec<_>>()
        .join(",");

        db.sql(&format!(
            "insert into auth.users(id, email)
         values ({}, 'author@example.invalid'),
                ({}, 'reader@example.invalid'),
                ({}, 'manager@example.invalid'),
                ({}, 'denied@example.invalid');
     insert into public.user_roles(user_id,role) values({},'lecturer'),({},'lecturer'),({},'admin'),({},'lecturer');
     insert into public.course_templates(id,title) values({},'Fictional shared template'),({},'Fictional private template');
     insert into public.course_runs(id,template_id,published) values({},{},false);
     insert into public.jobs(id,course_run_id,title,customer_name,delivery_type,status,amount,total_amount,currency,rate_unit,terms)
       values {job_values};
     insert into public.job_claims(job_id,lecturer_id,idempotency_key,status,amount,total_amount,currency,rate_unit,terms,terms_version)
       values {claim_values};",
            q(&author),
            q(&reader),
            q(&manager),
            q(&denied),
            q(&author),
            q(&reader),
            q(&manager),
            q(&denied),
            q(&template),
            q(&private_template),
            q(&run),
            q(&template),
        ))
        .await?;

        let category = db
            .sql("select id from public.knowledge_categories where kind='wiki' limit 1")
            .await?;
        let content = q(&json!({
            "type": "doc",
            "content": [{ "type": "paragraph", "content": [{ "type": "text", "text": "Fictional lesson" }] }],
        })
        .to_string());

        let page_res = save_wiki_page(&db, &author, None, None, "draft", &category, &content).await?;
        let page = page_res["page_id"]
            .as_str()
            .ok_or_else(|| QaError::new("missing page_id"))?
            .to_owned();

        let manage = |who: &str, rev: i64, target: &str, remove: bool| {
            let db = db.clone();
            let who = who.to_owned();
            let stmt = format!(
                "select public.manage_wiki_course_template({},{rev},{},{remove})",
                q(&page),
                q(target),
            );
            async move { db.actor(&who, &stmt).await }
        };

        assert_err_matches(manage(&author, 1, &private_template, false).await, "42501");
        manage(&author, 1, &template, false).await?;
        assert_eq!(
            list_wiki_templates(&db, &author, &page).await?,
            json!([{ "template_id": template, "title": "Fictional shared template", "archived": false }])
        );
        assert_err_matches(
            db.actor(
                &denied,
                &format!("select public.wiki_course_templates({})", q(&page)),
            )
            .await,
            "42501",
        );
        assert_err_matches(
            db.actor(
                &reader,
                &format!(
                    "select public.manage_wiki_course_template({},1,{},false)",
                    q(&page),
                    q(&template)
                ),
            )
            .await,
            "42501",
        );
        assert_err_matches(
            db.actor(&author, "select * from private.wiki_revision_course_templates")
                .await,
            "42501",
        );
        assert_eq!(
            db.sql(
                "select has_function_privilege('anon','public.wiki_course_templates(uuid)','execute')",
            )
            .await?,
            "f"
        );

        save_wiki_page(
            &db,
            &manager,
            Some(&page),
            Some(1),
            "published",
            &category,
            &content,
        )
        .await?;
        assert_eq!(
            list_wiki_templates(&db, &reader, &page).await?,
            json!([{ "template_id": template, "title": "Fictional shared template", "archived": false }])
        );
        save_wiki_page(
            &db,
            &author,
            Some(&page),
            Some(2),
            "draft",
            &category,
            &content,
        )
        .await?;
        assert_eq!(
            list_wiki_templates(&db, &author, &page).await?,
            json!([{ "template_id": template, "title": "Fictional shared template", "archived": false }])
        );
        assert_err_matches(manage(&author, 2, &template, false).await, "40001");

        db.sql(&format!(
            "update public.course_templates set archived_at=clock_timestamp() where id={}",
            q(&template)
        ))
        .await?;
        assert_eq!(
            list_wiki_templates(&db, &manager, &page).await?,
            json!([{ "template_id": template, "title": "Fictional shared template", "archived": true }])
        );
        assert_err_matches(manage(&manager, 3, &template, false).await, "42501");
        manage(&manager, 3, &template, true).await?;
        assert_eq!(list_wiki_templates(&db, &manager, &page).await?, json!([]));
        assert_eq!(
            list_wiki_templates(&db, &reader, &page).await?,
            json!([{ "template_id": template, "title": "Fictional shared template", "archived": true }])
        );
        assert_err_matches(
            db.sql(&format!(
                "delete from public.course_templates where id={}",
                q(&template)
            ))
            .await,
            "foreign key",
        );

        let scope = db
            .sql_json(&format!(
                "select private.deletion_scope('wiki_page',{})",
                q(&page)
            ))
            .await?;
        let has_wiki_rev_table = scope
            .as_array()
            .ok_or_else(|| QaError::new("expected deletion_scope array"))?
            .iter()
            .any(|entry| entry["table"] == "private.wiki_revision_course_templates");
        assert!(has_wiki_rev_table);

        db.sql(&format!(
            "update public.job_claims set status='cancelled' where job_id={} and lecturer_id={}",
            q(&reader_offer),
            q(&reader),
        ))
        .await?;
        assert_eq!(list_wiki_templates(&db, &reader, &page).await?, json!([]));
        assert_eq!(
            db.actor(
                &reader,
                &format!("select count(*) from public.wiki_pages where id={}", q(&page)),
            )
            .await?,
            "1"
        );

        // One shared wiki revision can contain isolated company references; an editor
        // with both memberships must still operate in the selected company only.
        let company_a = random_uuid();
        let company_b = random_uuid();
        let company_c = random_uuid();
        let template_a = random_uuid();
        let template_b = random_uuid();

        db.sql(&format!(
            "insert into public.organisations(id,name) values
      ({},'Fictional company A'),({},'Fictional company B'),({},'Fictional company C');
      insert into public.user_roles(user_id,role) values ({},'client'),({},'client');
      insert into public.client_organisation_memberships(user_id,organisation_id) values
        ({},{}),({},{}),({},{});
      insert into public.course_templates(id,title,owner_organisation_id) values
        ({},'Fictional template A',{}),({},'Fictional template B',{});",
            q(&company_a),
            q(&company_b),
            q(&company_c),
            q(&author),
            q(&reader),
            q(&author),
            q(&company_a),
            q(&author),
            q(&company_b),
            q(&reader),
            q(&company_a),
            q(&template_a),
            q(&company_a),
            q(&template_b),
            q(&company_b),
        ))
        .await?;

        takeover_company_fixture(&db, &manager, &company_a).await?;
        takeover_company_fixture(&db, &manager, &company_b).await?;

        let company_page_res =
            save_wiki_page(&db, &author, None, None, "draft", &category, &content).await?;
        let company_page = company_page_res["page_id"]
            .as_str()
            .ok_or_else(|| QaError::new("missing company_page.page_id"))?
            .to_owned();

        let link = |target: &str, company: Option<&str>, remove: bool, revision: i64| {
            let db = db.clone();
            let author = author.clone();
            let company_sql = match company {
                Some(c) => q(c),
                None => "null".to_owned(),
            };
            let stmt = format!(
                "select public.manage_wiki_course_template({},{revision},{},{remove},{company_sql})",
                q(&company_page),
                q(target),
            );
            async move { db.actor(&author, &stmt).await }
        };

        // Explicit wiki scope does not grant catalogue access to a company identity
        // with more than one active LMS membership.
        let catalogue_count = || {
            let db = db.clone();
            let author = author.clone();
            let stmt = format!(
                "select count(*) from public.course_templates where id in ({},{})",
                q(&template_a),
                q(&template_b),
            );
            async move { db.actor(&author, &stmt).await }
        };

        assert_eq!(catalogue_count().await?, "0");
        assert_err_matches(link(&template_b, Some(&company_a), false, 1).await, "42501");
        assert_err_matches(link(&template_b, None, false, 1).await, "42501");
        assert_err_matches(link(&template_a, Some(&company_c), false, 1).await, "42501");

        link(&template_a, Some(&company_a), false, 1).await?;
        link(&template_b, Some(&company_b), false, 1).await?;

        let list_a = scoped_list_wiki_templates(&db, &author, &company_page, Some(&company_a)).await?;
        assert_eq!(template_ids(&list_a), vec![template_a.as_str()]);
        let list_b = scoped_list_wiki_templates(&db, &author, &company_page, Some(&company_b)).await?;
        assert_eq!(template_ids(&list_b), vec![template_b.as_str()]);
        assert_eq!(
            scoped_list_wiki_templates(&db, &author, &company_page, None).await?,
            json!([])
        );
        assert_eq!(
            db.actor(
                &author,
                &format!(
                    "select id from public.wiki_course_template_choices({},{})",
                    q(&company_page),
                    q(&company_a),
                ),
            )
            .await?,
            template_a
        );
        assert_err_matches(link(&template_b, Some(&company_a), true, 1).await, "42501");

        save_wiki_page(
            &db,
            &manager,
            Some(&company_page),
            Some(1),
            "published",
            &category,
            &content,
        )
        .await?;
        let reader_a =
            scoped_list_wiki_templates(&db, &reader, &company_page, Some(&company_a)).await?;
        assert_eq!(template_ids(&reader_a), vec![template_a.as_str()]);
        assert_err_matches(
            scoped_list_wiki_templates(&db, &reader, &company_page, Some(&company_b)).await,
            "42501",
        );

        let rev_res = save_wiki_page(
            &db,
            &author,
            Some(&company_page),
            Some(2),
            "draft",
            &category,
            &content,
        )
        .await?;
        let revision = rev_res["version"]
            .as_i64()
            .ok_or_else(|| QaError::new("missing version"))?;
        let author_b =
            scoped_list_wiki_templates(&db, &author, &company_page, Some(&company_b)).await?;
        assert_eq!(template_ids(&author_b), vec![template_b.as_str()]);

        db.sql(&format!(
            "update public.client_organisation_memberships set removed_at=now() where user_id={} and organisation_id={}",
            q(&author),
            q(&company_b),
        ))
        .await?;
        assert_err_matches(
            link(&template_b, Some(&company_b), true, revision).await,
            "42501",
        );
        assert_err_matches(
            scoped_list_wiki_templates(&db, &author, &company_page, Some(&company_b)).await,
            "42501",
        );
        assert_eq!(catalogue_count().await?, "1");

        let manager_all = scoped_list_wiki_templates(&db, &manager, &company_page, None).await?;
        assert_eq!(
            template_ids(&manager_all),
            vec![template_a.as_str(), template_b.as_str()]
        );

        println!(
            "PASS wiki template references: caller visibility, draft revision CAS, immutable published snapshot, archive and delete boundaries"
        );
        Ok(())
    })
    .await
    .expect("db_wiki_course_templates failed");
}
