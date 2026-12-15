use super::*;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ActionInput {
    p_run_id: String,
    p_version_id: String,
    p_action: String,
    p_payload: Value,
}

struct Package {
    id: String,
    title: Option<String>,
    hash: String,
    lessons: Value,
    runtime: bool,
    practice: bool,
    published: bool,
    withdrawn: bool,
    clean: bool,
    progress: Value,
}
impl Package {
    fn item(&self, key: &str) -> bool {
        self.lessons
            .as_array()
            .is_some_and(|items| items.iter().any(|i| i["id"] == key))
    }
}
async fn load(
    db: &mut PgConnection,
    a: &Access,
    h5p: bool,
    key: Option<&str>,
) -> Result<Vec<Package>> {
    let query = if h5p {
        "select p.version_id::text as id,p.title,p.expected_sha256,p.practice,p.published_at::text,
         p.withdrawn_at::text,p.progress::text,p.completed_at::text,p.best_score::text as score,
         v.scanner_version,v.sha256,v.status,v.kind,v.document_status,v.mime_type
         from private.materials_h5p p left join private.materials_clean v on v.id=p.version_id
         where ($1::text is null or p.version_id=$1::text::uuid) order by p.published_at desc,p.version_id limit $2"
    } else {
        "select p.version_id::text as id,p.title,p.expected_sha256,p.playback,p.lessons::text,
         p.published_at::text,p.withdrawn_at::text,v.scanner_version,v.sha256,v.status,v.kind,v.document_status,v.mime_type
         from private.materials_scorm p left join private.materials_clean v on v.id=p.version_id
         where ($1::text is null or p.version_id=$1::text::uuid) order by p.published_at desc,p.version_id limit $2"
    };
    let mut rows = sqlx::query(query).bind(key).bind(LIMIT).fetch(db);
    let mut packages = Vec::new();
    while let Some(row) = std::future::poll_fn(|cx| rows.as_mut().poll_next(cx)).await {
        let r = row?;
        if packages.len() == MAX_PAYMENTS {
            return Err(ReadError::TooLarge);
        }
        let hash: String = r.try_get("expected_sha256")?;
        let field = |k: &'static str| r.try_get::<Option<&str>, _>(k);
        let clean = field("kind")? == Some(if h5p { "h5p_package" } else { "scorm_package" })
            && field("status")? == Some("clean")
            && field("document_status")? == Some("clean")
            && field("mime_type")? == Some("application/zip")
            && field("sha256")? == Some(hash.as_str())
            && field("scanner_version")?.is_some_and(|v| {
                v.starts_with("ClamAV ")
                    || v == "Luminovia file format validation v1"
                    || (!a.internal && v == "Academy file validation v1 (no malware scan)")
            });
        let progress = if h5p && field("progress")?.is_some() {
            json!({"completed":field("completed_at")?.is_some(),"score":field("score")?.map(decode).transpose()?})
        } else {
            Value::Null
        };
        packages.push(Package {
            id: r.try_get("id")?,
            title: r.try_get("title")?,
            hash,
            clean,
            published: field("published_at")?.is_some(),
            withdrawn: field("withdrawn_at")?.is_some(),
            practice: h5p && r.try_get("practice")?,
            runtime: !h5p && field("playback")? == Some("runtime"),
            lessons: if h5p {
                Value::Null
            } else {
                field("lessons")?
                    .map(decode)
                    .transpose()?
                    .unwrap_or_default()
            },
            progress,
        });
    }
    Ok(packages)
}
async fn list(db: &mut PgConnection, p: Run, h5p: bool) -> Result<Value> {
    let a = access(db, &p.p_run_id).await?;
    let packages = load(db, &a, h5p, None).await?;
    let mut completed = BTreeMap::<String, Vec<String>>::new();
    if !h5p {
        let rows:Vec<(String,String)>=sqlx::query_as("select version_id::text,item_id from private.materials_completed order by item_id limit $1").bind(LIMIT).fetch_all(db).await?;
        for (version, item) in bounded(rows)? {
            completed.entry(version).or_default().push(item);
        }
    }
    let mut visible = Vec::new();
    for p in packages {
        if !p.published
            || p.withdrawn
            || !p.clean
            || (!a.premium && (p.runtime || (h5p && !p.practice)))
        {
            continue;
        }
        let mut item = json!({"id":p.id,"title":p.title,"sha256":p.hash});
        if h5p {
            item["progress"] = p.progress;
            if p.practice {
                item["practice"] = json!(true);
            }
        } else {
            item["lessons"] = p.lessons;
            item["completed"] = json!(completed.remove(&p.id).unwrap_or_default());
            if p.runtime {
                item["playback"] = json!("runtime");
            }
        }
        visible.push(item);
    }
    Ok(
        json!({"can_publish":a.staff&&a.writable,"can_complete":a.learner&&a.writable,"packages":visible}),
    )
}
pub(super) async fn scorm(db: &mut PgConnection, p: Run) -> Result<Value> {
    list(db, p, false).await
}
pub(super) async fn h5p(db: &mut PgConnection, p: Run) -> Result<Value> {
    list(db, p, true).await
}

async fn lock_package(db: &mut PgConnection, key: &str, h5p: bool) -> Result<()> {
    let q = if h5p {
        sqlx::query(
            "select version_id from private.materials_do_h5p where version_id=$1::text::uuid for update",
        )
    } else {
        sqlx::query(
            "select version_id from private.materials_do_scorm where version_id=$1::text::uuid for update",
        )
    };
    q.bind(key).fetch_optional(db).await?.ok_or(DENIED)?;
    Ok(())
}
pub(super) async fn runtime_target(
    db: &mut PgConnection,
    a: &Access,
    key: &str,
    item: &str,
    write: bool,
) -> Result<()> {
    if !a.premium || item.contains('\0') {
        return Err(DENIED);
    }
    if write {
        lock_package(db, key, false).await?;
    }
    let p = load(db, a, false, Some(key)).await?.pop().ok_or(DENIED)?;
    if !p.clean || !p.runtime || !p.published || p.withdrawn || !p.item(item) {
        return Err(DENIED);
    }
    Ok(())
}

fn lessons(v: &Value) -> Result<()> {
    let items = v.as_array().ok_or(BAD)?;
    check((1..=100).contains(&items.len()))?;
    let mut seen = BTreeSet::new();
    for item in items {
        keys(item, &["title", "id"])?;
        let key = str_key(item, "id")?;
        check(
            (1..=160).contains(&key.chars().count())
                && seen.insert(key)
                && (1..=200).contains(&str_key(item, "title")?.trim_matches(' ').chars().count()),
        )?;
    }
    Ok(())
}

async fn progress(db: &mut PgConnection, p: &Package, v: &Value) -> Result<()> {
    keys(v, &["completed", "score"])?;
    let done = v["completed"].as_bool().ok_or(BAD)?;
    let score = if v["score"].is_null() {
        None
    } else {
        check(v["score"].is_number())?;
        if p.practice {
            return Err(DENIED);
        }
        check(
            v["score"]
                .as_f64()
                .is_some_and(|n| (0.0..=1.0).contains(&n)),
        )?;
        Some(v["score"].as_f64().ok_or(BAD)?.abs().to_string())
    };
    learner(db).await?;
    let existing=sqlx::query_as::<_,(Option<String>,Option<String>)>("select best_score::text,completed_at::text from private.materials_do_score where version_id=$1::text::uuid for update")
        .bind(&p.id).fetch_optional(&mut *db).await?;
    // Numeric values in [0,1] have one integer digit. Compare their decimal
    // expansions without narrowing an existing high-precision score to f64.
    let canonical = |s: &str| {
        if s.contains('.') {
            s.trim_end_matches('0').trim_end_matches('.').to_owned()
        } else {
            s.to_owned()
        }
    };
    let best = if let Some((Some(previous), _)) = &existing
        && score
            .as_deref()
            .is_none_or(|s| canonical(s) <= canonical(previous))
    {
        Some(previous.as_str())
    } else {
        score.as_deref()
    };
    let save = match (&existing, done) {
        (Some((_, None)), true) => {
            "update private.materials_do_score set updated_at=$3::text::timestamptz,completed_at=$3::text::timestamptz,best_score=$2::text::numeric where version_id=$1::text::uuid"
        }
        (Some(_), _) => {
            "update private.materials_do_score set updated_at=$3::text::timestamptz,best_score=$2::text::numeric where version_id=$1::text::uuid"
        }
        (None, true) => {
            "insert into private.materials_do_score(version_id,user_id,completed_at,best_score,updated_at) values($1::text::uuid,auth.uid(),$3::text::timestamptz,$2::text::numeric,$3::text::timestamptz)"
        }
        (None, false) => {
            "insert into private.materials_do_score(version_id,user_id,best_score,updated_at) values($1::text::uuid,auth.uid(),$2::text::numeric,$3::text::timestamptz)"
        }
    };
    if sqlx::query(save)
        .bind(&p.id)
        .bind(best)
        .bind(jiff::Timestamp::now().to_string())
        .execute(db)
        .await?
        .rows_affected()
        != 1
    {
        return Err(CONFLICT);
    }
    Ok(())
}

async fn apply(db: &mut PgConnection, input: ActionInput, h5p: bool) -> Result<Value> {
    let a = lock(db, &input.p_run_id, false).await?;
    let key = id(&input.p_version_id)?;
    let v = &input.p_payload;
    let action = input.p_action.as_str();
    let completion = action == if h5p { "progress" } else { "complete" };
    check(
        (completion || matches!(action, "publish" | "withdraw"))
            && v.is_object()
            && canonical(v).len() <= 140000,
    )?;
    if (completion && !a.learner) || (!completion && !a.staff) {
        return Err(DENIED);
    }
    lock_package(db, &key, h5p).await?;
    let p = load(db, &a, h5p, Some(&key)).await?.pop().ok_or(DENIED)?;
    let practice = if action == "publish" {
        v["practice"] == true
    } else {
        p.practice
    };
    let runtime = v["playback"] == "runtime";
    if !a.premium && ((h5p && !practice) || (!h5p && (p.runtime || runtime))) {
        return Err(DENIED);
    }
    if action == "withdraw" && *v == json!({}) && p.withdrawn {
        return Ok(json!(true));
    }
    if !p.clean || p.withdrawn {
        return Err(DENIED);
    }
    if completion {
        check(p.published)?;
        if h5p {
            progress(db, &p, v).await?;
        } else {
            keys(v, &["item_id"])?;
            let item = str_key(v, "item_id")?;
            check(!p.runtime && p.item(item))?;
            learner(db).await?;
            sqlx::query("insert into private.materials_do_completed(version_id,user_id,item_id,reportable) values($1::text::uuid,auth.uid(),$2,$3) on conflict do nothing")
 .bind(&key).bind(item).bind(a.premium).execute(db).await?;
        }
        return Ok(json!(true));
    }
    if action == "withdraw" {
        check(*v == json!({}) && p.published)?;
        let q = if h5p {
            sqlx::query(
                "update private.materials_do_practice set withdrawn_at=$2::text::timestamptz where version_id=$1::text::uuid",
            )
        } else {
            sqlx::query(
                "update private.materials_do_publish set withdrawn_at=$2::text::timestamptz where version_id=$1::text::uuid",
            )
        };
        q.bind(&key).bind(jiff::Timestamp::now().to_string()).execute(&mut *db).await?;
    } else {
        let title = str_key(v, "title")?.trim_matches(' ');
        check((1..=200).contains(&title.chars().count()) && str_key(v, "sha256")? == p.hash)?;
        if h5p {
            keys(v, &["sha256", "title", "practice"])?;
            check(v.get("practice").is_none_or(Value::is_boolean))?;
        } else {
            keys(v, &["sha256", "title", "playback", "lessons"])?;
            check(v.get("playback").is_none() || runtime)?;
            lessons(&v["lessons"])?;
        }
        if p.published {
            if p.title.as_deref() != Some(title)
                || if h5p {
                    p.practice != practice
                } else {
                    p.runtime != runtime || p.lessons != v["lessons"]
                }
            {
                return Err(CONFLICT);
            }
            return Ok(json!(true));
        }
        if h5p {
            sqlx::query("update private.materials_do_practice set title=$2,practice=$3,published_at=$4::text::timestamptz where version_id=$1::text::uuid")
 .bind(&key).bind(title).bind(practice).bind(jiff::Timestamp::now().to_string()).execute(&mut *db).await?;
        } else {
            let count=sqlx::query("select 1 from private.materials_do_publish where published_at is not null and withdrawn_at is null limit 20").fetch_all(&mut *db).await?.len();
            if count >= 20 {
                return Err(CONFLICT);
            }
            sqlx::query("update private.materials_do_publish set title=$2,lessons=$3::text::jsonb,published_at=$5::text::timestamptz,playback=$4 where version_id=$1::text::uuid")
 .bind(&key).bind(title).bind(v["lessons"].to_string()).bind(if runtime{"runtime"}else{"static"}).bind(jiff::Timestamp::now().to_string()).execute(&mut *db).await?;
        }
    }
    let prefix = if h5p { "h5p" } else { "scorm" };
    audit(
        db,
        &a.run,
        &format!("course.{prefix}_{action}"),
        json!({"version_id":key}),
    )
    .await?;
    Ok(json!(true))
}
pub(super) async fn h5p_action(db: &mut PgConnection, p: ActionInput) -> Result<Value> {
    apply(db, p, true).await
}
pub(super) async fn scorm_action(db: &mut PgConnection, p: ActionInput) -> Result<Value> {
    apply(db, p, false).await
}
