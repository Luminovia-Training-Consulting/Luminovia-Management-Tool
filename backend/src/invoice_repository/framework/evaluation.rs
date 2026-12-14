//! Course evaluation policy, aggregates and optimistic revision protocol.
use super::*;
const ROLES: [&str; 3] = ["learner", "company", "lecturer"];
const KINDS: [&str; 5] = ["lecturer", "company", "class", "course", "participant"];
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Run {
    p_run_id: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Comments {
    p_run_id: String,
    p_rater_role: String,
    p_subject_kind: String,
    p_subject_id: String,
    p_after: Option<String>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Save {
    p_run_id: String,
    p_rater_role: String,
    p_subject_kind: String,
    p_subject_id: String,
    p_comment: String,
    p_score: i32,
    p_expected_version: i32,
}

#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
struct Target {
    role: String,
    kind: String,
    label: String,
    id: String,
}
impl Target {
    fn render(&self) -> Value {
        json!({"rater_role":self.role,"subject_kind":self.kind,"subject_id":self.id,"label":self.label})
    }
    fn rated(&self, score: i32, comment: &str, version: i32) -> Value {
        let mut item = self.render();
        item["score"] = json!(score);
        item["comment"] = json!(comment);
        item["version"] = json!(version);
        item
    }
}
struct Context {
    run: String,
    actor: String,
    learner: bool,
    manager: bool,
    client: bool,
    teacher: bool,
    writable: bool,
    verified: bool,
    complete: bool,
    subjects: BTreeMap<(String, String), String>,
}
impl Context {
    fn can_rate(&self, t: &Target) -> bool {
        let other = t.id != self.actor;
        match t.role.as_str() {
            "learner" => self.learner && (t.kind == "company" || (t.kind == "lecturer" && other)),
            "company" => self.client && t.kind == "lecturer" && other,
            "lecturer" => {
                self.teacher
                    && (matches!(t.kind.as_str(), "course" | "company" | "class")
                        || (t.kind == "participant" && other))
            }
            _ => false,
        }
    }
    fn can_read(&self, t: &Target, written: bool) -> bool {
        let kind = t.kind.as_str();
        let role = t.role.as_str();
        let own = t.id == self.actor;
        self.manager
            || (self.teacher
                && ((kind == "lecturer" && own)
                    || (role == "lecturer" && matches!(kind, "course" | "company" | "class"))))
            || (self.client
                && (kind == "lecturer"
                    || (kind == "company" && matches!(role, "learner" | "lecturer"))
                    || (role == "lecturer" && matches!(kind, "class" | "course" | "participant"))))
            || (self.learner
                && ((kind == "participant" && own) || (!written && kind == "lecturer")))
    }
    fn target(&self, role: String, kind: String, id: String) -> Result<Target> {
        if !ROLES.contains(&role.as_str()) || !KINDS.contains(&kind.as_str()) {
            return Err(BAD);
        }
        parse_uuid_bytes(&id).map_err(|_| BAD)?;
        let id = id.to_ascii_lowercase();
        let label = self
            .subjects
            .get(&(kind.clone(), id.clone()))
            .ok_or(DENIED)?
            .clone();
        Ok(Target {
            role,
            kind,
            label,
            id,
        })
    }
    async fn load(db: &mut PgConnection, run: String) -> Result<Self> {
        parse_uuid_bytes(&run).map_err(|_| BAD)?;
        let run = run.to_ascii_lowercase();
        let row=sqlx::query("select manager,client,teacher,learner,organisation_id::text,title,name,edition,expires_at::text,
            verified,actor::text,customer from private.evaluation_courses where id=$1::text::uuid")
            .bind(&run).fetch_optional(&mut *db).await?.ok_or(DENIED)?;
        let now = Timestamp::now();
        let last = sqlx::query_scalar::<_, String>(
            "select ends_at::text from private.evaluation_slots s
            where course_run_id=$1::text::uuid order by s.ends_at desc limit 1",
        )
        .bind(&run)
        .fetch_optional(&mut *db)
        .await?;
        let complete = last
            .as_deref()
            .map(stamp)
            .transpose()?
            .is_some_and(|t| t < now);
        let mut ctx = Self {
            run,
            actor: row.try_get("actor")?,
            learner: row.try_get("learner")?,
            manager: row.try_get("manager")?,
            client: row.try_get("client")?,
            teacher: row.try_get("teacher")?,
            verified: row.try_get("verified")?,
            writable: complete
                && (row.try_get::<&str, _>("edition")? == "internal"
                    || row
                        .try_get::<Option<&str>, _>("expires_at")?
                        .map(stamp)
                        .transpose()?
                        .is_some_and(|t| t > now)),
            complete,
            subjects: BTreeMap::new(),
        };
        if !complete {
            return Ok(ctx);
        }
        let customer = ctx.learner || ctx.client || ctx.manager || row.try_get("customer")?;
        ctx.subjects
            .insert(("course".into(), ctx.run.clone()), row.try_get("title")?);
        if customer {
            ctx.subjects.insert(
                ("company".into(), row.try_get("organisation_id")?),
                row.try_get("name")?,
            );
        }
        let subjects=bounded(sqlx::query_as::<_,(String,String,String)>("select 'lecturer',id::text,display_name from private.evaluation_lecturers where run_id=$1::text::uuid
            union all select 'participant',id::text,display_name from private.evaluation_participants where run_id=$1::text::uuid
            union all select 'class',id::text,name from private.evaluation_classes where run_id=$1::text::uuid limit $2")
            .bind(&ctx.run).bind(LIMIT).fetch_all(db).await?)?;
        for (kind, id, mut label) in subjects {
            if kind == "class" && !customer {
                label.clear()
            }
            ctx.subjects.insert((kind, id), label);
        }
        Ok(ctx)
    }
}
pub(super) async fn list(db: &mut PgConnection, args: Run) -> Result<Value> {
    let ctx = Context::load(db, args.p_run_id).await?;
    if !ctx.complete {
        return Ok(
            json!({"completed":false,"writable":false,"targets":[],"mine":[],"summaries":[]}),
        );
    }
    let mut targets = BTreeSet::new();
    for ((kind, id), label) in &ctx.subjects {
        for role in ROLES {
            let target = Target {
                role: role.to_owned(),
                kind: kind.clone(),
                label: label.clone(),
                id: id.clone(),
            };
            if ctx.can_rate(&target) {
                targets.insert(target);
            }
        }
    }
    let rows=bounded(sqlx::query("select subject_kind,subject_id::text,rater_role,score::int,mine,version,
        case when mine then comment end as own_comment,display_name,company,class from private.evaluation_ratings
        where run_id=$1::text::uuid limit $2").bind(&ctx.run).bind(LIMIT).fetch_all(db).await?)?;
    let mut mine = BTreeMap::new();
    let mut totals = BTreeMap::<Target, (i64, i64)>::new();
    for r in rows {
        let kind: String = r.try_get("subject_kind")?;
        let id: String = r.try_get("subject_id")?;
        let label = match ctx.subjects.get(&(kind.clone(), id.clone())) {
            Some(s) => s.clone(),
            None if ctx.manager => r
                .try_get::<Option<String>, _>("display_name")?
                .or(r.try_get("company")?)
                .or(r.try_get("class")?)
                .unwrap_or_default(),
            None => continue,
        };
        let t = Target {
            role: r.try_get("rater_role")?,
            kind,
            label,
            id,
        };
        let score: i32 = r.try_get("score")?;
        if r.try_get::<bool, _>("mine")? && targets.contains(&t) {
            mine.insert(
                t.clone(),
                t.rated(score, r.try_get("own_comment")?, r.try_get("version")?),
            );
        }
        if ctx.can_read(&t, false) {
            let total = totals.entry(t).or_default();
            total.0 += i64::from(score);
            total.1 += 1;
        }
    }
    let summaries = totals
        .into_iter()
        .map(|(t, (sum, count))| {
            let mut item = t.render();
            item["count"] = json!(count);
            item["average"] = json!(((sum * 100 + count / 2) / count) as f64 / 100.0);
            item["can_read_comments"] = json!(ctx.can_read(&t, true));
            item
        })
        .collect::<Vec<_>>();
    Ok(
        json!({"completed":true,"writable":ctx.writable,"targets":targets.iter().map(Target::render).collect::<Vec<_>>(),
        "mine":mine.into_values().collect::<Vec<_>>(),"summaries":summaries}),
    )
}
pub(super) async fn comments(db: &mut PgConnection, q: Comments) -> Result<Value> {
    if let Some(after) = &q.p_after {
        parse_uuid_bytes(after).map_err(|_| BAD)?;
    }
    let ctx = Context::load(db, q.p_run_id).await?;
    if !ctx.complete {
        return Err(DENIED);
    }
    let subject = q.p_subject_id.to_ascii_lowercase();
    let target = match ctx.target(
        q.p_rater_role.clone(),
        q.p_subject_kind.clone(),
        subject.clone(),
    ) {
        Ok(t) => t,
        Err(ReadError::Denied) if ctx.manager => {
            sqlx::query("select id from private.evaluation_ratings where run_id=$1::text::uuid and rater_role=$2 and subject_kind=$3
                and subject_id=$4::text::uuid limit 1").bind(&ctx.run).bind(&q.p_rater_role).bind(&q.p_subject_kind).bind(&subject)
                .fetch_optional(&mut *db).await?.ok_or(DENIED)?;
            Target {
                role: q.p_rater_role,
                kind: q.p_subject_kind,
                id: subject,
                label: String::new(),
            }
        }
        Err(e) => return Err(e),
    };
    if !ctx.can_read(&target, true) {
        return Err(DENIED);
    }
    let mut page=sqlx::query_as::<_,(String,String,i32)>("select id::text,comment,score::int from private.evaluation_ratings
        where run_id=$1::text::uuid and rater_role=$2 and subject_kind=$3 and subject_id=$4::text::uuid
        and ($5::text is null or id>$5::text::uuid) order by id limit 26")
        .bind(ctx.run).bind(target.role).bind(target.kind).bind(target.id).bind(q.p_after).fetch_all(db).await?;
    let more = page.len() > 25;
    page.truncate(25);
    let next = if more {
        page.last().map(|r| &r.0)
    } else {
        None
    };
    let items = page
        .iter()
        .map(|(id, comment, score)| json!({"id":id,"comment":comment,"score":score}))
        .collect::<Vec<_>>();
    Ok(json!({"items":items,"next":next}))
}
pub(super) async fn save(db: &mut PgConnection, q: Save) -> Result<Value> {
    let expected = q.p_expected_version;
    let comment = q.p_comment.trim_matches([' ', '\t', '\n', '\r']);
    if expected < 0 || !(1..=5).contains(&q.p_score) || comment.chars().count() > 2000 {
        return Err(BAD);
    }
    let ctx = Context::load(db, q.p_run_id).await?;
    if !ctx.writable || !ctx.verified {
        return Err(DENIED);
    }
    let t = ctx.target(q.p_rater_role, q.p_subject_kind, q.p_subject_id)?;
    if !ctx.can_rate(&t) {
        return Err(DENIED);
    }

    persist(db, &ctx.run, &t, q.p_score, comment, expected).await
}
pub(in crate::invoice_repository) async fn dispatch_rating(
    db: &mut PgConnection,
    run: &str,
    class: &str,
    score: i32,
    comment: &str,
    expected: i32,
) -> Result<Value> {
    let target = Target {
        role: "lecturer".into(),
        kind: "class".into(),
        label: String::new(),
        id: class.into(),
    };
    let value = persist(db, run, &target, score, comment, expected).await?;
    sqlx::query("update private.class_vote_own set available_via_dispatch=true where run_id=$1::text::uuid and subject_id=$2::text::uuid returning id")
        .bind(run).bind(class).fetch_optional(db).await?.ok_or(DENIED)?;
    Ok(json!({"score":value["score"],"version":value["version"],"comment":value["comment"]}))
}
async fn persist(
    db: &mut PgConnection,
    run: &str,
    t: &Target,
    score: i32,
    comment: &str,
    expected: i32,
) -> Result<Value> {
    let version = expected.checked_add(1).ok_or(BAD)?;
    let prior=sqlx::query_as::<_,(i32,i32,String)>("select version,score::int,comment from private.evaluation_rating
        where run_id=$1::text::uuid and rater_role=$2 and subject_kind=$3 and subject_id=$4::text::uuid for update")
        .bind(run).bind(&t.role).bind(&t.kind).bind(&t.id).fetch_optional(&mut *db).await?;
    if let Some((v, s, c)) = &prior
        && *v == version
        && *s == score
        && c == comment
    {
        return Ok(t.rated(*s, c, *v));
    }
    if prior.as_ref().map_or(0, |p| p.0) != expected {
        return Err(ReadError::Conflict);
    }
    let sql = if expected == 0 {
        "insert into private.evaluation_rating(run_id,user_id,rater_role,subject_kind,subject_id,score,comment)
         values($1::text::uuid,auth.uid(),$2,$3,$4::text::uuid,$5,$6) returning id::text,version"
    } else {
        "update private.evaluation_rating set score=$5,comment=$6,version=$7 where run_id=$1::text::uuid and rater_role=$2
         and subject_kind=$3 and subject_id=$4::text::uuid and version=$8 returning id::text,version"
    };
    let mut write = sqlx::query_as::<_, (String, i32)>(sql)
        .bind(run)
        .bind(&t.role)
        .bind(&t.kind)
        .bind(&t.id)
        .bind(score)
        .bind(comment);
    if expected != 0 {
        write = write.bind(version).bind(expected)
    }
    let (id, actual) = write
        .fetch_optional(&mut *db)
        .await?
        .ok_or(ReadError::Conflict)?;
    if actual != version {
        return Err(ReadError::Conflict);
    }
    sqlx::query(
        "insert into private.evaluation_revision(evaluation_id,version) values($1::text::uuid,$2)",
    )
    .bind(id)
    .bind(version)
    .execute(db)
    .await?;
    Ok(t.rated(score, comment, version))
}
