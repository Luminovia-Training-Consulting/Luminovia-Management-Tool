use super::*;
use crate::invoice_repository::submission_policy::{assignment_due, may_attempt};
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Read {
    p_run_id: String,
    p_assignment_id: Option<String>,
    #[serde(default)]
    p_offset: i32,
}

pub(super) async fn read(db: &mut PgConnection, p: Read) -> Result<Value> {
    let s = Scope::load(db, &p.p_run_id, false).await?;
    let manage = s.staff || s.editor;
    if !(manage || s.learner) {
        return Err(DENIED);
    }
    if p.p_offset < 0 {
        return Err(BAD);
    }
    let rows=sqlx::query("select d.id::text,d.title,d.due_at::text,d.published_version,d.definition::text from private.coursework_definitions d
        where ($1 and latest) or (not $1 and version=published_version) order by d.title,d.id limit 100").bind(manage).fetch_all(&mut *db).await?;
    let mut list = Vec::new();
    for r in &rows {
        list.push(json!({"id":text(r,"id")?,"title":text(r,"title")?,"due_at":instant(text(r,"due_at")?)?,"published_version":r.try_get::<Option<i32>,_>("published_version")?}));
    }
    let mut detail = Value::Null;
    if let Some(key) = p.p_assignment_id {
        let key = id(&key)?;
        setting(db, "assignment", &key).await?;
        let r = rows
            .iter()
            .find(|r| text(r, "id").ok() == Some(key.as_str()))
            .ok_or(DENIED)?;
        detail = data(r, "definition")?;
        detail["published_version"] = json!(r.try_get::<Option<i32>, _>("published_version")?);
        let state = eligibility(db, &s, &key, stamp(text(r, "due_at")?)?).await?;
        detail["can_submit"] = json!(state.allowed);
        detail["effective_due_at"] = json!(utc(state.due));
        detail["extensions"] = if manage {
            extensions(db).await?
        } else {
            json!([])
        };
        detail["teams"] = teams(db, s.staff).await?;
        detail["attempts"] = attempts(db, &s, p.p_offset).await?;
    }
    Ok(json!({"can_manage":manage&&s.writable,"assignments":list,"detail":detail}))
}
pub(super) struct Eligibility {
    pub(super) allowed: bool,
    pub(super) due: Timestamp,
    pub(super) team: Option<String>,
    pub(super) rubric: Option<String>,
    pub(super) attempt: i32,
}
pub(super) async fn eligibility(
    db: &mut PgConnection,
    s: &Scope,
    key: &str,
    shown: Timestamp,
) -> Result<Eligibility> {
    let team=sqlx::query("select id::text,due_at::text,max_attempts::int,rubric::text from private.coursework_teams where mine")
        .fetch_optional(&mut *db).await?;
    let due = team
        .as_ref()
        .map(|r| optional(r, "due_at"))
        .transpose()?
        .flatten()
        .map(stamp)
        .transpose()?;
    let extension = current_extension(db, &s.actor).await?.map(|(_, due)| due);
    let deadline = |base: Timestamp| assignment_due(base, due, extension);
    let mut state = Eligibility {
        allowed: false,
        due: deadline(shown),
        team: None,
        rubric: None,
        attempt: 0,
    };
    if !s.learner || !s.enrolled || !s.writable {
        return Ok(state);
    }
    let Some(published)=sqlx::query("select due_at::text,max_attempts::int from private.coursework_definitions where id=$1::text::uuid and version=published_version")
        .bind(key).fetch_optional(&mut *db).await? else{return Ok(state)};
    let mut limit = n(&published, "max_attempts")?;
    if let Some(r) = team {
        limit = r
            .try_get::<Option<i32>, _>("max_attempts")?
            .unwrap_or(limit);
        state.team = Some(r.try_get("id")?);
        state.rubric = r.try_get("rubric")?;
    }
    // A prior release does not apply to a newer, unreviewed submission.
    let mut history=sqlx::query("select a.attempt_no::int,r.version::int,r.state
        from private.coursework_attempts a left join private.coursework_reviews r on r.attempt_id=a.id and r.state<>'draft'
        where a.team_id=$1::text::uuid or ($1::text is null and a.team_id is null and a.user_id=auth.uid())")
        .bind(&state.team).fetch(&mut *db);
    let mut best = None;
    while let Some(row) = std::future::poll_fn(|cx| history.as_mut().poll_next(cx)).await {
        let row = row?;
        let rank = (
            n(&row, "attempt_no")?,
            row.try_get::<Option<i32>, _>("version")?,
        );
        if best.as_ref().is_none_or(|(prior, _)| rank > *prior) {
            best = Some((rank, row.try_get::<Option<String>, _>("state")?));
        }
    }
    let number = best.as_ref().map(|((n, _), _)| *n);
    let review = best.as_ref().and_then(|(_, value)| value.as_deref());
    state.attempt = number.unwrap_or(0);
    state.allowed = may_attempt(number, review, limit)
        && jiff::Timestamp::now() < deadline(stamp(text(&published, "due_at")?)?);
    Ok(state)
}
pub(super) async fn current_extension(
    db: &mut PgConnection,
    user: &str,
) -> Result<Option<(i32, Timestamp)>> {
    let row=super::super::ordered_rows::latest(db,sqlx::query("select version::int,due_at::text from private.coursework_extensions where user_id=$1::text::uuid").bind(user),"version").await?;
    row.map(|r| Ok((n(&r, "version")?, stamp(text(&r, "due_at")?)?)))
        .transpose()
}
async fn extensions(db: &mut PgConnection) -> Result<Value> {
    let rows=super::super::ordered_rows::first(db,sqlx::query("select e.user_id::text,e.version,e.due_at::text from private.coursework_extensions e order by e.user_id,e.version desc")).await?;
    let mut items = Vec::new();
    for r in rows {
        items.push(json!({"user_id":text(&r,"user_id")?,"version":n(&r,"version")?,"due_at":instant(text(&r,"due_at")?)?}));
    }
    Ok(Value::Array(items))
}
async fn teams(db: &mut PgConnection, staff: bool) -> Result<Value> {
    let mut members: BTreeMap<String, Vec<String>> = BTreeMap::new();
    if staff {
        let rows:Vec<(String,String)>=sqlx::query_as("select team_id::text,user_id::text from private.coursework_members order by user_id limit 1001").fetch_all(&mut *db).await?;
        for (team, user) in rows {
            members.entry(team).or_default().push(user)
        }
    }
    let rows=sqlx::query("select id::text,title,due_at::text,version,max_attempts::int,rubric::text,locked from private.coursework_teams order by title,id limit 50").fetch_all(db).await?;
    let mut items = Vec::new();
    for r in rows {
        let key = text(&r, "id")?;
        items.push(json!({"id":key,"title":text(&r,"title")?,"due_at":optional(&r,"due_at")?.map(instant).transpose()?,
            "version":n(&r,"version")?,"max_attempts":r.try_get::<Option<i32>,_>("max_attempts")?,
            "rubric":data(&r,"rubric")?,"locked":flag(&r,"locked")?,"member_ids":members.remove(key).unwrap_or_default()}));
    }
    Ok(Value::Array(items))
}
async fn attempts(db: &mut PgConnection, s: &Scope, offset: i32) -> Result<Value> {
    let rows=sqlx::query("select a.id::text,a.user_id::text,a.display_name,a.attempt_no::int,a.file_version_id::text,a.file_name,a.submitted_at::text,
        a.team_title,a.assignment_version,a.team_rubric::text,a.rubric::text,a.team_id::text,a.mine,a.current_member,
        exists(select from private.coursework_members m where m.team_id=a.team_id and m.status is not null) active_team
        from private.coursework_attempts a
        where a.active or a.team_id is not null or a.user_id=auth.uid() order by a.attempt_no desc,a.id offset $1 limit 25")
        .bind(offset).fetch_all(&mut *db).await?;
    let ids = rows
        .iter()
        .map(|r| text(r, "id"))
        .collect::<Result<Vec<_>>>()?;
    let mut reviews = BTreeMap::<String, PgRow>::new();
    if !ids.is_empty() {
        let current = super::super::ordered_rows::first(
            db,
            sqlx::query(
                "select attempt_id::text,version from private.coursework_reviews
             where attempt_id=any($1::text[]::uuid[]) order by attempt_id,version desc",
            )
            .bind(ids),
        )
        .await?;
        if !current.is_empty() {
            let attempts: Vec<String> = current
                .iter()
                .map(|r| r.try_get("attempt_id"))
                .collect::<std::result::Result<_, _>>()?;
            let versions: Vec<i32> = current
                .iter()
                .map(|r| r.try_get("version"))
                .collect::<std::result::Result<_, _>>()?;
            let payloads = sqlx::query("select attempt_id::text,version,state,scores::text,feedback,private_note from private.coursework_reviews
                where (attempt_id,version) in (select * from unnest($1::text[]::uuid[],$2::int[]))")
                .bind(attempts).bind(versions).fetch_all(&mut *db).await?;
            for review in payloads {
                if reviews
                    .insert(review.try_get("attempt_id")?, review)
                    .is_some()
                {
                    return Err(INVALID);
                }
            }
            if reviews.len() != current.len() {
                return Err(STALE);
            }
        }
    }
    let mut items = Vec::new();
    for r in rows {
        let author = text(&r, "user_id")?;
        let eligible = if s.staff {
            Some(
                author != s.actor
                    && !flag(&r, "mine")?
                    && flag(
                        &r,
                        if optional(&r, "team_id")?.is_some() {
                            "active_team"
                        } else {
                            "current_member"
                        },
                    )?,
            )
        } else {
            None
        };
        let review = if let Some(r) = reviews.remove(text(&r, "id")?) {
            let state = text(&r, "state")?;
            json!({"state":state,"version":n(&r,"version")?,"scores":data(&r,"scores")?,
            "feedback":text(&r,"feedback")?,"private_note":optional(&r,"private_note")?})
        } else {
            Value::Null
        };
        items.push(json!({"id":text(&r,"id")?,"user_id":author,"display_name":text(&r,"display_name")?,"attempt_no":n(&r,"attempt_no")?,
            "file_version_id":text(&r,"file_version_id")?,"file_name":text(&r,"file_name")?,"submitted_at":instant(text(&r,"submitted_at")?)?,
            "team_title":optional(&r,"team_title")?,"rubric_version":n(&r,"assignment_version")?,"import_eligible":eligible,
            "rubric":data(&r,if optional(&r,"team_rubric")?.is_some(){"team_rubric"}else{"rubric"})?,"review":review}));
    }
    Ok(Value::Array(items))
}
