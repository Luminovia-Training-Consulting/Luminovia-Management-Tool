//! Ported from `scripts/unified-search-db-tests.mjs`.
//! Disposable PostgreSQL replay: actual resource ACLs, pagination and revocation.

use std::collections::HashSet;

use serde_json::{Value, json};

use crate::qa;
use crate::qa::QaError;
use crate::qa::contracts::ContractValidator;
use crate::qa::db::{TestDatabase, q, with_default_test_database};
use crate::qa::util::random_uuid;

async fn search(
    db: &TestDatabase,
    who: &str,
    text: &str,
    kind: &str,
    cursor: Option<(&str, &str, &str)>,
    aal: &str,
) -> Result<Value, QaError> {
    let (c_kind, c_title, c_id) = match cursor {
        Some((k, t, i)) => (q(k), q(t), q(i)),
        None => ("null".to_owned(), "null".to_owned(), "null".to_owned()),
    };
    let raw = db
        .actor_with_aal(
            who,
            aal,
            &format!(
                "select public.unified_search({},{},{c_kind},{c_title},{c_id},40)",
                q(text),
                q(kind),
            ),
        )
        .await?;
    let val: Value = serde_json::from_str(&raw)?;
    ContractValidator::portal().validate_rpc_response("unified_search", 200, &val)?;
    Ok(val)
}

fn item_ids(page: &Value) -> Result<Vec<String>, QaError> {
    let items = page["items"]
        .as_array()
        .ok_or_else(|| QaError::new("search items must be array"))?;
    items
        .iter()
        .map(|row| {
            row["id"]
                .as_str()
                .map(str::to_owned)
                .ok_or_else(|| QaError::new("search item missing id"))
        })
        .collect()
}

#[tokio::test]
async fn db_unified_search() {
    if !qa::require_portal_test_mode("db_unified_search") {
        return;
    }

    with_default_test_database("unified_search", |db| async move {
        let owner = random_uuid();
        let peer = random_uuid();
        let admin = random_uuid();
        let learner = random_uuid();

        let user_values = [&owner, &peer, &admin, &learner]
            .iter()
            .map(|id| format!("({},{})", q(id), q(&format!("{id}@example.invalid"))))
            .collect::<Vec<_>>()
            .join(",");
        db.sql(&format!(
            "insert into auth.users(id,email)values{user_values};insert into public.user_roles(user_id,role)values({owner},'lecturer'),({peer},'lecturer'),({admin},'admin'),({learner},'participant');",
            owner = q(&owner),
            peer = q(&peer),
            admin = q(&admin),
            learner = q(&learner),
        ))
        .await?;

        let own_file = random_uuid();
        let foreign_file = random_uuid();
        let room = random_uuid();
        let msg = random_uuid();
        let task = random_uuid();
        let template = random_uuid();
        let run = random_uuid();
        let other_run = random_uuid();

        let mut dm_pair = [owner.as_str(), peer.as_str()];
        dm_pair.sort_unstable();
        let dm_key = dm_pair.join(":");

        db.sql(&format!(
            "insert into public.documents(id,owner_id,uploaded_by,scope,kind,original_name,mime_type,size_bytes,status,client_id)values({own_file},{owner},{owner},'personal','material','Needle file ä %_&?#.pdf','application/pdf',1,'clean',{c1}),({foreign_file},{peer},{peer},'personal','material','Needle private peer.pdf','application/pdf',1,'clean',{c2});\n insert into public.chat_rooms(id,kind,title,owner_id,dm_key)values({room},'dm','Needle private DM',{owner},{dm_key});insert into public.chat_members(room_id,user_id)values({room},{owner}),({room},{peer});\n insert into public.messages(id,room_id,sender_id,body,client_id,request_hash)values({msg},{room},{owner},'Needle private body',{c3},'fictional-search-hash');\n insert into private.work_tasks(id,creator_id,assignee_id,scope,title,client_id,request_payload)values({task},{owner},{owner},'private','Needle own task',{c4},'{{}}');\n insert into public.course_templates(id,title)values({template},'Needle enrolled course');insert into public.course_runs(id,template_id)values({run},{template}),({other_run},{template});insert into public.course_enrolments(course_run_id,user_id,status,enrolled_by)values({run},{learner},'enrolled',{admin});",
            own_file = q(&own_file),
            foreign_file = q(&foreign_file),
            owner = q(&owner),
            peer = q(&peer),
            c1 = q(&random_uuid()),
            c2 = q(&random_uuid()),
            room = q(&room),
            dm_key = q(&dm_key),
            msg = q(&msg),
            c3 = q(&random_uuid()),
            task = q(&task),
            c4 = q(&random_uuid()),
            template = q(&template),
            run = q(&run),
            other_run = q(&other_run),
            learner = q(&learner),
            admin = q(&admin),
        ))
        .await?;

        assert_eq!(
            item_ids(&search(&db, &owner, "%_", "files", None, "aal1").await?)?,
            vec![own_file.clone()]
        );

        let mut result = search(&db, &owner, "Needle", "", None, "aal1").await?;
        let serialized = serde_json::to_string(&result)?;
        let items = result["items"]
            .as_array()
            .ok_or_else(|| QaError::new("search items must be array"))?;
        assert!(items.iter().any(|row| row["id"] == own_file));
        assert!(items.iter().any(|row| row["id"] == msg));
        assert!(!items.iter().any(|row| row["id"] == task));
        assert!(!items.iter().any(|row| {
            row["kind"] == "tasks"
                || row["url"]
                    .as_str()
                    .is_some_and(|u| u.starts_with("/workbench"))
        }));

        let err = search(&db, &owner, "Needle", "tasks", None, "aal1")
            .await
            .unwrap_err();
        assert!(err.matches("Invalid search page"), "{err}");
        let err = search(
            &db,
            &owner,
            "Needle",
            "",
            Some(("tasks", "needle", &task)),
            "aal1",
        )
        .await
        .unwrap_err();
        assert!(err.matches("Invalid search page"), "{err}");
        assert!(!serialized.contains(&foreign_file));

        let file = items
            .iter()
            .find(|row| row["id"] == own_file)
            .ok_or_else(|| QaError::new("missing ownFile in search results"))?;
        let file_url = file["url"]
            .as_str()
            .ok_or_else(|| QaError::new("file row missing url"))?;
        let parsed_url = reqwest::Url::parse("https://example.invalid")
            .map_err(|e| QaError::new(e.to_string()))?
            .join(file_url)
            .map_err(|e| QaError::new(e.to_string()))?;
        let q_param = parsed_url
            .query_pairs()
            .find(|(k, _)| k == "q")
            .map(|(_, v)| v.into_owned());
        assert_eq!(q_param.as_deref(), Some("Needle file ä %_&?#.pdf"));
        assert!(!file_url.chars().any(|c| c.is_whitespace() || c == '\\'));

        let privileged = serde_json::to_string(
            &search(&db, &admin, "Needle", "", None, "aal1").await?,
        )?;
        assert!(!privileged.contains(&own_file));
        assert!(!privileged.contains(&msg));
        assert!(!privileged.contains(&task));
        println!(
            "PASS Universal search preserves own file and private DM boundaries, excludes retired tasks, including permission administrators; exact Unicode URL escaping"
        );

        // This is a security-definer projection, so direct-table RLS alone cannot
        // filter hidden messages. Exercise both identities and the p_limit boundary.
        let visible_message = random_uuid();
        db.sql(&format!(
            "insert into public.messages(id, room_id, sender_id, body, client_id, request_hash)\n         values ({vm}, {room}, {owner}, 'Needle visible message', {cid}, 'fixture');",
            vm = q(&visible_message),
            room = q(&room),
            owner = q(&owner),
            cid = q(&random_uuid()),
        ))
        .await?;
        db.actor(
            &owner,
            &format!("select public.hide_chat_message({})", q(&msg)),
        )
        .await?;
        let personal = search(&db, &owner, "Needle", "chats", None, "aal1").await?;
        let personal_ids = item_ids(&personal)?;
        assert!(!personal_ids.contains(&msg));
        assert!(personal_ids.contains(&visible_message));

        let other = search(&db, &peer, "Needle", "chats", None, "aal1").await?;
        let other_ids = item_ids(&other)?;
        assert!(other_ids.contains(&msg));
        assert!(other_ids.contains(&visible_message));

        let single_page = db
            .actor_json(
                &owner,
                "select public.unified_search('Needle','chats',null,null,null,1)",
            )
            .await?;
        ContractValidator::portal().validate_rpc_response("unified_search", 200, &single_page)?;
        assert_eq!(single_page["items"].as_array().map(Vec::len), Some(1));
        assert_eq!(single_page["items"][0]["id"], visible_message);
        assert_eq!(single_page["has_more"], false);
        assert_eq!(single_page["next_cursor"], Value::Null);

        assert_eq!(
            db.sql(
                "select has_function_privilege('anon','public.unified_search(text,text,text,text,uuid,integer)','execute')",
            )
            .await?,
            "f"
        );
        assert_eq!(
            db.sql(
                "select has_function_privilege('authenticated','public.unified_search(text,text,text,text,uuid,integer)','execute')",
            )
            .await?,
            "t"
        );
        assert_eq!(
            db.sql(
                "select has_function_privilege('service_role','public.unified_search(text,text,text,text,uuid,integer)','execute')",
            )
            .await?,
            "f"
        );
        println!(
            "PASS Personally hidden messages are excluded before universal-search pagination without changing peer visibility or grants"
        );

        let literal_message = random_uuid();
        let near_message = random_uuid();
        let literal = "!%_\\Ärger";
        db.sql(&format!(
            "insert into public.messages(id,room_id,sender_id,body,client_id,request_hash)\n      values ({lm},{room},{owner},{lit},{c1},'fixture'),\n             ({nm},{room},{owner},'Fictional !abcXaerger',{c2},'fixture');",
            lm = q(&literal_message),
            nm = q(&near_message),
            room = q(&room),
            owner = q(&owner),
            lit = q(&format!("Fictional {literal}")),
            c1 = q(&random_uuid()),
            c2 = q(&random_uuid()),
        ))
        .await?;
        assert_eq!(
            item_ids(
                &search(&db, &owner, &literal.to_lowercase(), "chats", None, "aal1").await?
            )?,
            vec![literal_message]
        );
        assert_eq!(
            search(&db, &admin, literal, "chats", None, "aal1").await?["items"],
            json!([])
        );
        let err = search(&db, &learner, "Needle", "", None, "aal1")
            .await
            .unwrap_err();
        assert!(err.matches("Active account required"), "{err}");
        println!(
            "PASS Participant portal access is denied even with legacy course enrolment"
        );

        db.sql(&format!(
            "insert into public.documents(owner_id, uploaded_by, scope, kind, original_name, mime_type, size_bytes, status, client_id)\n         select {owner},\n                {owner},\n                'personal',\n                'material',\n                'PageNeedle ' || lpad(i::text, 4, '0') || '.txt',\n                'text/plain',\n                1,\n                'clean',\n                gen_random_uuid()\n         from generate_series(1, 1005) i;",
            owner = q(&owner),
        ))
        .await?;

        let mut seen = HashSet::new();
        let mut cursor: Option<(String, String, String)> = None;
        loop {
            let page = search(
                &db,
                &owner,
                "PageNeedle",
                "files",
                cursor
                    .as_ref()
                    .map(|(k, t, i)| (k.as_str(), t.as_str(), i.as_str())),
                "aal1",
            )
            .await?;
            for row_id in item_ids(&page)? {
                assert!(seen.insert(row_id), "duplicate row in paginated search");
            }
            let next = &page["next_cursor"];
            cursor = if next.is_null() {
                None
            } else {
                let k = next["kind"]
                    .as_str()
                    .ok_or_else(|| QaError::new("next_cursor missing kind"))?
                    .to_owned();
                let t = next["title"]
                    .as_str()
                    .ok_or_else(|| QaError::new("next_cursor missing title"))?
                    .to_owned();
                let i = next["id"]
                    .as_str()
                    .ok_or_else(|| QaError::new("next_cursor missing id"))?
                    .to_owned();
                Some((k, t, i))
            };
            assert_eq!(page["has_more"], cursor.is_some());
            if cursor.is_none() {
                break;
            }
        }
        assert_eq!(seen.len(), 1005);
        println!(
            "PASS Stable server cursor discovers all 1005 authorized records beyond REST cap without duplicates"
        );

        assert_eq!(
            search(&db, &owner, "%_", "files", None, "aal1").await?["items"]
                .as_array()
                .map(Vec::len),
            Some(1)
        );
        db.sql(&format!(
            "update public.chat_members\n         set removed_at=now()\n         where room_id = {room}\n           and user_id = {owner};\n        update public.documents\n        set deleted_at=now()\n        where id = {own_file};",
            room = q(&room),
            owner = q(&owner),
            own_file = q(&own_file),
        ))
        .await?;
        result = search(&db, &owner, "Needle", "", None, "aal1").await?;
        let after_ids = item_ids(&result)?;
        assert!(!after_ids.contains(&msg) && !after_ids.contains(&own_file));
        println!(
            "PASS Literal wildcard characters stay literal; current file removal and chat revocation hide results immediately"
        );

        let err = db
            .actor(&owner, "select public.unified_search('N')")
            .await
            .unwrap_err();
        assert!(err.matches("22023"), "{err}");
        let err = db
            .actor(&owner, "select public.unified_search('Needle','bogus')")
            .await
            .unwrap_err();
        assert!(err.matches("22023"), "{err}");
        let err = db
            .actor(
                &owner,
                "select public.unified_search('Needle','',null,'partial',null,40)",
            )
            .await
            .unwrap_err();
        assert!(err.matches("22023"), "{err}");
        assert_eq!(
            db.sql(
                "select has_function_privilege('anon','public.unified_search(text,text,text,text,uuid,integer)','execute')",
            )
            .await?,
            "f"
        );
        db.sql(&format!(
            "update public.profiles\n               set active= false\n               where id = {}",
            q(&owner)
        ))
        .await?;
        let err = search(&db, &owner, "Needle", "", None, "aal1")
            .await
            .unwrap_err();
        assert!(err.matches("42501"), "{err}");
        println!(
            "PASS Strict queries/cursors, anonymous denial and immediate existing-identity suspension"
        );
        println!("6 unified search PostgreSQL groups passed");
        Ok(())
    })
    .await
    .expect("db_unified_search failed");
}
