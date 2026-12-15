use super::*;
use std::collections::BTreeSet;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Input {
    p_run_id: String,
    p_package: Value,
}
const SET: &str = "H5P.SingleChoiceSet 1.11";
const BINARY: &str = "H5P.TrueFalse 1.8";
const MULTI: &str = "H5P.MultiChoice 1.16";
fn label(v: &Value, max: usize) -> Result<()> {
    ensure((1..=max).contains(&string(v)?.trim_matches(' ').chars().count()))
}
fn source(s: &str) -> bool {
    if s.chars().count() > 500 || s.contains('\\') || s.chars().any(char::is_whitespace) {
        return false;
    }
    let Some((scheme, rest)) = s.split_once("://") else {
        return false;
    };
    if !(scheme.eq_ignore_ascii_case("https") || scheme.eq_ignore_ascii_case("http")) {
        return false;
    }
    let Some(server) = rest.split(['/', '?', '#']).next() else {
        return false;
    };
    let name = if let Some((name, port)) = server.split_once(':') {
        if !(1..=5).contains(&port.len()) || !port.bytes().all(|b| b.is_ascii_digit()) {
            return false;
        }
        name
    } else {
        server
    };
    !name.is_empty()
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-'))
}
fn credits(v: &Value) -> Result<&str> {
    exact(
        v,
        &[
            "title",
            "language",
            "library",
            "license",
            "authors",
            "source_url",
            "license_notice",
            "changes",
        ],
    )?;
    label(&v["title"], 150)?;
    let language = string(&v["language"])?;
    ensure(
        language == "und"
            || language.len() == 2 && language.bytes().all(|b| b.is_ascii_lowercase()),
    )?;
    let library = string(&v["library"])?;
    ensure(matches!(
        library,
        SET | BINARY | MULTI | "H5P.QuestionSet 1.20" | "H5P.QuestionSet 1.21"
    ))?;
    let license = string(&v["license"])?;
    ensure(matches!(license, "CC0-1.0" | "CC-BY-4.0"))?;
    if !v["source_url"].is_null() {
        ensure(source(string(&v["source_url"])?))?;
    }
    if !v["license_notice"].is_null() {
        ensure(string(&v["license_notice"])?.chars().count() <= 1000)?;
    }
    let authors = v["authors"].as_array().ok_or(BAD)?;
    let changes = v["changes"].as_array().ok_or(BAD)?;
    ensure(
        authors.len() <= 10
            && changes.len() <= 10
            && (license != "CC-BY-4.0" || !authors.is_empty()),
    )?;
    for a in authors {
        exact(a, &["name", "role"])?;
        label(&a["name"], 150)?;
        ensure(matches!(
            string(&a["role"])?,
            "Author" | "Editor" | "Licensee" | "Originator"
        ))?;
    }
    for c in changes {
        exact(c, &["date", "author", "log"])?;
        label(&c["date"], 100)?;
        label(&c["author"], 150)?;
        label(&c["log"], 500)?;
    }
    Ok(library)
}
fn entry(v: &Value, meta: &Value, group: bool) -> Result<(Value, Value)> {
    exact(v, &["question", "library", "subcontent"])?;
    let parent = string(&meta["library"])?;
    let kind = string(&v["library"])?;
    let item = assessments::bank::item(&v["question"])?;
    let mut attribution = meta.clone();
    if !v["subcontent"].is_null() {
        ensure(group && credits(&v["subcontent"])? == kind)?;
        attribution["subcontent"] = v["subcontent"].clone();
    }
    let options = item["options"].as_array().ok_or(INVALID)?;
    if parent == SET {
        ensure(
            kind == SET && item["correct"] == 0 && options.len() <= 4 && v["subcontent"].is_null(),
        )?;
    } else {
        ensure(
            matches!(kind, BINARY | MULTI)
                && (group || kind == parent)
                && (kind != BINARY || options.len() == 2),
        )?;
    }
    let mut labels = BTreeSet::new();
    for option in options {
        ensure(labels.insert(string(option)?.to_lowercase()))?;
    }
    Ok((item, attribution))
}
pub(super) async fn question(db: &mut PgConnection, p: Input) -> Result<Value> {
    import(db, p, false).await
}
pub(super) async fn collection(db: &mut PgConnection, p: Input) -> Result<Value> {
    import(db, p, true).await
}
async fn import(db: &mut PgConnection, p: Input, group: bool) -> Result<Value> {
    let run = id(&p.p_run_id)?;
    let v = p.p_package;
    exact(
        &v,
        &[
            "package_sha256",
            "attribution",
            if group { "questions" } else { "question" },
        ],
    )?;
    ensure(canonical(&v).len() <= if group { 131072 } else { 65536 })?;
    let hash = string(&v["package_sha256"])?;
    ensure(
        hash.len() == 64
            && hash
                .bytes()
                .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()),
    )?;
    let meta = &v["attribution"];
    let library = credits(meta)?;
    ensure(
        group
            == matches!(
                library,
                SET | "H5P.QuestionSet 1.20" | "H5P.QuestionSet 1.21"
            ),
    )?;
    let rows = if group {
        v["questions"].as_array().ok_or(BAD)?.clone()
    } else {
        vec![json!({"question":v["question"],"library":library,"subcontent":null})]
    };
    ensure((1..=20).contains(&rows.len()))?;
    let items = rows
        .iter()
        .map(|row| entry(row, meta, group))
        .collect::<Result<Vec<_>>>()?;
    assessments::lock(db, &run, true).await?;
    let (org,manager):(String,bool)=sqlx::query_as("select organisation_id::text,manager from private.assessment_course where staff and writable").fetch_optional(&mut *db).await?.ok_or(DENIED)?;
    sqlx::query("select pg_advisory_xact_lock(hashtextextended('h5p-bank-import:'||$1::text||':'||$2::text,0))").bind(&org).bind(hash).execute(&mut *db).await?;
    let existing=sqlx::query("select package_position::int,question_id::text,attribution::text,content::text from private.package_imports where package_sha256=$1 order by package_position limit 21").bind(hash).fetch_all(&mut *db).await?;
    if !existing.is_empty() && existing.len() != items.len() {
        return Err(CONFLICT);
    }
    let mut keys = Vec::with_capacity(items.len());
    if existing.is_empty() {
        let topic = string(&meta["title"])?
            .chars()
            .take(120)
            .collect::<String>();
        let title = topic.trim_matches(' ');
        ensure(!title.is_empty())?;
        let mut contents = Vec::with_capacity(items.len());
        let mut credits = Vec::with_capacity(items.len());
        let mut positions = Vec::with_capacity(items.len());
        for (index, (question, attribution)) in items.iter().enumerate() {
            keys.push(super::super::request_keys::fresh()?);
            contents.push(question.to_string());
            credits.push(attribution.to_string());
            positions.push(index as i32 + 1);
        }

        // Separate statements are intentional. Each scoped view must see
        // the preceding writes, including the bank rows checked by audit.
        let expected = keys.len() as u64;
        let heads = sqlx::query(
            "insert into private.package_write_heads(id,organisation_id,author_id,revision)
            select q.id,$1::text::uuid,auth.uid(),1 from unnest($2::text[]::uuid[]) as q(id)",
        )
        .bind(&org)
        .bind(&keys)
        .execute(&mut *db)
        .await?;
        if heads.rows_affected() != expected {
            return Err(CONFLICT);
        }
        let revisions=sqlx::query("insert into private.package_write_revisions(question_id,revision,content,topic,difficulty,archived,created_by)
            select q.id,1,q.content::jsonb,$3,'introductory',false,auth.uid()
            from unnest($1::text[]::uuid[],$2::text[]) as q(id,content)")
            .bind(&keys).bind(contents).bind(title).execute(&mut *db).await?;
        if revisions.rows_affected() != expected {
            return Err(CONFLICT);
        }
        let audits =
            sqlx::query(crate::admin_activity::ASSESS_LOCK_AUDIT_COURSE_QUESTION_BANK_SAVE)
                .bind(&keys)
                .bind(json!({"run_id":run,"revision":1,"archived":false}).to_string())
                .fetch_all(&mut *db)
                .await?;
        if audits.len() != keys.len() {
            return Err(CONFLICT);
        }
        let imported=sqlx::query("insert into private.package_write_imports(organisation_id,package_sha256,package_position,question_id,attribution,imported_by)
            select $1::text::uuid,$2,q.pos,q.id,q.credit::jsonb,auth.uid()
            from unnest($3::int[],$4::text[]::uuid[],$5::text[]) as q(pos,id,credit)")
            .bind(&org).bind(hash).bind(positions).bind(&keys).bind(credits).execute(&mut *db).await?;
        if imported.rows_affected() != expected {
            return Err(CONFLICT);
        }
    } else {
        for (n, (old, (question, attribution))) in existing.iter().zip(&items).enumerate() {
            if old.try_get::<i32, _>(0)? != n as i32 + 1
                || decode(old.try_get(2)?)? != *attribution
                || decode(old.try_get::<Option<&str>, _>(3)?.ok_or(CONFLICT)?)? != *question
            {
                return Err(CONFLICT);
            }
            keys.push(old.try_get(1)?);
        }
    }

    // Read the current revisions even on replay. The order of a SQL result
    // must not change the original question-to-attribution pairing.
    let rows = sqlx::query(
        "select id::text,revision,content::text,topic,difficulty,archived,own
        from private.assessment_bank where id=any($1::text[]::uuid[]) limit 21",
    )
    .bind(&keys)
    .fetch_all(db)
    .await?;
    if rows.len() != keys.len() {
        return Err(CONFLICT);
    }
    let mut bank = std::collections::BTreeMap::new();
    for row in rows {
        bank.insert(row.try_get::<String, _>("id")?, row);
    }
    let mut receipts = Vec::with_capacity(items.len());
    for (key, (_, attribution)) in keys.into_iter().zip(items) {
        let r = bank.remove(&key).ok_or(CONFLICT)?;
        receipts.push(json!({
            "id":key, "revision":r.try_get::<i32,_>("revision")?,
            "content":decode(r.try_get("content")?)?, "topic":r.try_get::<&str,_>("topic")?,
            "difficulty":r.try_get::<&str,_>("difficulty")?, "archived":r.try_get::<bool,_>("archived")?,
            "can_edit":manager||r.try_get::<Option<bool>,_>("own")?.unwrap_or(false),
            "h5p_attribution":attribution
        }));
    }
    if group {
        Ok(json!({"questions":receipts}))
    } else {
        receipts.pop().ok_or(INVALID)
    }
}
