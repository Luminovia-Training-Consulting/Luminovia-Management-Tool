//! Company course evaluations and moderated profile reviews have independent
//! visibility rules. Never mix review comments into the scores response.
use super::*;
const PAGE: usize = 25;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Query {
    p_user_id: Option<String>,
    p_search: String,
    p_after: Option<String>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Profile {
    p_user_id: String,
}

async fn directory(
    db: &mut PgConnection,
    search: &str,
    mut cursor: Option<String>,
) -> Result<Value> {
    let needle = search.to_lowercase();
    let mut list = Vec::new();
    let mut next = None;
    'pages: loop {
        let rows = sqlx::query_as::<_, (String, String)>(
            "select id::text,display_name from private.feedback_people
            where $1::text is null or id>$1::text::uuid order by id limit 512",
        )
        .bind(cursor.as_deref())
        .fetch_all(&mut *db)
        .await?;
        let done = rows.len() < 512;
        for (id, name) in rows {
            cursor = Some(id.clone());
            if !name.to_lowercase().contains(&needle) {
                continue;
            }
            if list.len() == PAGE {
                next = list.last().map(|(_, id): &(String, String)| id.clone());
                break 'pages;
            }
            list.push((name, id));
        }
        if done {
            break;
        }
    }
    list.sort_unstable();
    let people = list
        .into_iter()
        .map(|(name, id)| json!({"id":id,"display_name":name}))
        .collect::<Vec<_>>();
    Ok(json!({"lecturers":people,"next":next}))
}
async fn minutes(db: &mut PgConnection, user: &str, at: Timestamp) -> Result<i64> {
    let rows=bounded(sqlx::query_as::<_,(String,String,Option<i32>)>("select starts_at::text,ends_at::text,break_minutes::int
        from private.feedback_delivery where lecturer_id=$1::text::uuid and ends_at<=$2::text::timestamptz limit $3")
        .bind(user).bind(utc(at)).bind(LIMIT).fetch_all(db).await?)?;
    let mut sum = 0_i64;
    for (a, b, pause) in rows {
        let duration = stamp(&b)?
            .as_microsecond()
            .checked_sub(stamp(&a)?.as_microsecond())
            .ok_or(ReadError::Invalid)?;
        let minutes = duration.div_euclid(60_000_000) - i64::from(pause.unwrap_or_default());
        sum = sum.checked_add(minutes).ok_or(ReadError::Invalid)?;
    }
    Ok(sum)
}
async fn scores(
    db: &mut PgConnection,
    user: &str,
    mut cursor: Option<String>,
    now: Timestamp,
) -> Result<(Vec<Value>, Option<String>)> {
    let mut scores = Vec::new();
    let mut next = None;
    let mut finished = BTreeMap::<String, bool>::new();
    loop {
        let rows=sqlx::query_as::<_,(String,String,String,i32)>("select id::text,run_id::text,rater_role::text,score::int
            from private.feedback_scores where lecturer_id=$1::text::uuid and ($2::text is null or id>$2::text::uuid)
            order by id limit 128").bind(user).bind(&cursor).fetch_all(&mut *db).await?;
        let done = rows.len() < 128;
        let missing = rows
            .iter()
            .filter_map(|(_, id, _, _)| (!finished.contains_key(id)).then_some(id))
            .collect::<BTreeSet<_>>();
        if !missing.is_empty() {
            let dates=bounded(sqlx::query_as::<_,(String,String)>("select course_run_id::text,ends_at::text
                from private.feedback_sessions where course_run_id=any($1::text[]::uuid[]) limit $2")
                .bind(missing.iter().map(|s|s.as_str()).collect::<Vec<_>>()).bind(LIMIT).fetch_all(&mut *db).await?)?;
            for (id, end) in dates {
                *finished.entry(id).or_insert(true) &= stamp(&end)? < now;
            }
            for key in missing {
                finished.entry(key.clone()).or_insert(false);
            }
        }
        for (id, run, role, score) in rows {
            cursor = Some(id.clone());
            if !finished[&run] {
                continue;
            }
            if scores.len() == PAGE {
                return Ok((scores, next));
            }
            scores.push(json!({"id":id,"rater_role":role,"score":score}));
            next = Some(id);
        }
        if done {
            return Ok((scores, None));
        }
    }
}
pub(super) async fn company(db: &mut PgConnection, q: Query) -> Result<Value> {
    for id in [&q.p_after, &q.p_user_id].into_iter().flatten() {
        parse_uuid_bytes(id).map_err(|_| BAD)?;
    }
    if q.p_search.chars().count() > 100 || (q.p_user_id.is_some() && !q.p_search.is_empty()) {
        return Err(BAD);
    }
    sqlx::query("select organisation_id from private.dashboard_memberships limit 1")
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    let Some(user) = q.p_user_id else {
        return directory(db, &q.p_search, q.p_after).await;
    };
    let now = Timestamp::now();
    let (id, name) = sqlx::query_as::<_, (String, String)>(
        "select id::text,display_name from private.feedback_people where id=$1::text::uuid",
    )
    .bind(user)
    .fetch_optional(&mut *db)
    .await?
    .ok_or(DENIED)?;
    let duration = minutes(db, &id, now).await?;
    let topics = bounded(
        sqlx::query_as::<_, (String, String, String, Option<String>)>(
            "select id::text,label_de,label_en,valid_until::text
        from private.feedback_topics where user_id=$1::text::uuid order by label_de,id limit $2",
        )
        .bind(&id)
        .bind(LIMIT)
        .fetch_all(&mut *db)
        .await?,
    )?;
    let mut qualifications = Vec::new();
    for (topic, de, en, expires) in topics {
        if expires
            .as_deref()
            .map(stamp)
            .transpose()?
            .is_none_or(|t| t > now)
        {
            qualifications.push(json!({"id":topic,"label_de":de,"label_en":en}));
        }
    }
    let (reviews, next) = scores(db, &id, q.p_after, now).await?;
    Ok(
        json!({"lecturer":{"id":id,"display_name":name,"teaching_minutes":duration},
        "qualifications":qualifications,"reviews":reviews,"next":next}),
    )
}
pub(super) async fn reviews(db: &mut PgConnection, profile: Profile) -> Result<Value> {
    let id = profile.p_user_id;
    parse_uuid_bytes(&id).map_err(|_| BAD)?;
    sqlx::query("select id from private.profile_people where id=$1::text::uuid")
        .bind(&id)
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    let rows=sqlx::query("select id::text,course_run_id::text,created_at::text,updated_at::text,rating::int,comment,version::int,
        mine,hidden,deleted_at is not null as deleted,title,status::text,moderator,reviewer_id::text,reason,premium,client,member,staff,participant,own_profile
        from private.profile_reviews where lecturer_id=$1::text::uuid order by created_at desc,id limit 100").bind(id).fetch_all(db).await?;
    let mut reviews = Vec::new();
    for row in rows {
        let flag = |name: &str| row.try_get::<bool, _>(name);
        let own = flag("mine")?;
        let hidden = flag("hidden")?;
        let moderator = flag("moderator")?;
        if flag("deleted")?
            || !flag("premium")?
            || row.try_get::<Option<&str>, _>("status")? != Some("completed")
            || (hidden && !own && !moderator)
        {
            continue;
        }
        if !flag("own_profile")? {
            let allowed = if flag("client")? {
                flag("member")?
            } else {
                flag("staff")? || flag("participant")?
            };
            if !allowed {
                continue;
            }
        }
        let text = |name: &str| row.try_get::<Option<&str>, _>(name);
        let date = |name: &str| -> Result<Option<String>> {
            text(name)?.map(super::super::records::instant).transpose()
        };
        reviews.push(json!({"id":text("id")?,"course_run_id":text("course_run_id")?,"course_title":text("title")?,
            "rating":row.try_get::<i32,_>("rating")?,"comment":text("comment")?,"version":row.try_get::<i32,_>("version")?,
            "created_at":date("created_at")?,"updated_at":date("updated_at")?,"mine":own,"reviewer_label":if own{"self"}else{"participant"},
            "reviewer_id":text("reviewer_id")?,"hidden":hidden,"moderation_reason":if own||moderator{text("reason")?}else{Some("")}}));
    }
    Ok(Value::Array(reviews))
}
