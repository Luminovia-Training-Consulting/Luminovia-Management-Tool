use super::*;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Read {
    p_run_id: String,
    p_revision: Option<i32>,
    p_learner_id: Option<String>,
    #[serde(default)]
    p_offset: i32,
}

pub(super) struct Paper {
    pub revision: i32,
    pub title: String,
    pub opens: Timestamp,
    pub closes: Timestamp,
    pub deadline: Timestamp,
    pub personal: Timestamp,
    pub threshold: i32,
    pub second: bool,
    pub published: Option<String>,
    pub questions: Value,
}
impl Paper {
    pub(super) fn overlaps(&self, others: &[Paper], end: Timestamp) -> bool {
        others.iter().any(|e| {
            e.revision != self.revision
                && e.published.is_some()
                && e.opens < end
                && self.opens < e.deadline
        })
    }
}

// A revision-specific allowance replaces the learner's general allowance,
// including when it shortens the deadline. Keep a frequency table so the
// largest remaining value can be found without crossing all exams and people.
#[derive(Clone, Default)]
struct Allowances {
    counts: std::collections::BTreeMap<i32, usize>,
    own: i32,
}
impl Allowances {
    fn add(&mut self, minutes: i32, mine: bool) {
        *self.counts.entry(minutes).or_default() += 1;
        if mine {
            self.own = minutes;
        }
    }
    fn replace(&mut self, base: Option<i32>, minutes: i32, mine: bool) -> Result<()> {
        if let Some(base) = base {
            let count = self.counts.get_mut(&base).ok_or(INVALID)?;
            *count -= 1;
            if *count == 0 {
                self.counts.remove(&base);
            }
        }
        self.add(minutes, mine);
        Ok(())
    }
    fn times(&self) -> (i32, i32) {
        (
            self.counts.keys().next_back().copied().unwrap_or_default(),
            self.own,
        )
    }
}
type Head = (i32, i32, bool);
type ByPerson = std::collections::HashMap<String, Head>;
#[derive(Default)]
struct Times {
    base: ByPerson,
    overrides: std::collections::HashMap<i32, ByPerson>,
}

pub(in crate::invoice_repository) const HISTORY:&str="select learner_id::text,own,exam_revision,revision,extra_minutes from private.assessment_time_history
 where (exam_revision is null or exam_revision=any($1::integer[])) and ($2::text[] is null or learner_id=any($2::text[]::uuid[]))";

async fn times(db: &mut PgConnection, exams: &[i32], people: Option<&[String]>) -> Result<Times> {
    let mut result = Times::default();
    let mut count = 0;
    let mut rows = sqlx::query_as::<_, (String, bool, Option<i32>, i32, i32)>(HISTORY)
        .bind(exams)
        .bind(people)
        .fetch(db);
    while let Some(row) = std::future::poll_fn(|cx| rows.as_mut().poll_next(cx)).await {
        let (person, own, exam, revision, minutes) = row?;
        let map = match exam {
            None => &mut result.base,
            Some(key) => result.overrides.entry(key).or_default(),
        };
        let head = map.entry(person).or_insert_with(|| {
            count += 1;
            (0, 0, false)
        });
        if count > MAX_PAYMENTS {
            return Err(ReadError::TooLarge);
        }
        if revision > head.0 {
            *head = (revision, minutes, own)
        }
    }
    Ok(result)
}
async fn deadlines(
    db: &mut PgConnection,
    revisions: &[i32],
) -> Result<std::collections::HashMap<i32, (i32, i32)>> {
    let heads = times(db, revisions, None).await?;
    let mut defaults = Allowances::default();
    for &(_, minutes, mine) in heads.base.values() {
        defaults.add(minutes, mine);
    }
    let mut result = revisions
        .iter()
        .map(|&r| (r, defaults.times()))
        .collect::<std::collections::HashMap<_, _>>();
    for (revision, people) in heads.overrides {
        let mut active = defaults.clone();
        for (person, (_, minutes, mine)) in people {
            active.replace(heads.base.get(&person).map(|h| h.1), minutes, mine)?;
        }
        result.insert(revision, active.times());
    }
    Ok(result)
}
pub(super) async fn prior(
    db: &mut PgConnection,
    exam: i32,
    person: &str,
) -> Result<Option<(i32, i32)>> {
    let heads = times(db, &[exam], Some(&[person.to_owned()])).await?;
    Ok(heads
        .overrides
        .get(&exam)
        .and_then(|people| people.get(person))
        .map(|h| (h.0, h.1)))
}
pub(super) async fn papers(db: &mut PgConnection, staff: bool) -> Result<Vec<Paper>> {
    let rows=bounded(sqlx::query("select v.revision,v.title,v.opens_at::text,v.closes_at::text,v.pass_percent::int,v.second_reviewer_required,
 v.published_at::text,v.questions::text from private.assessment_text_exams v order by v.revision desc limit $1").bind(LIMIT).fetch_all(&mut *db).await?)?;
    if rows.is_empty() {
        return Ok(Vec::new());
    }
    let revisions = rows
        .iter()
        .map(|r| r.try_get::<i32, _>("revision"))
        .collect::<std::result::Result<Vec<_>, _>>()?;
    let times = deadlines(db, &revisions).await?;
    let mut result = Vec::new();
    for (r, revision) in rows.into_iter().zip(revisions) {
        let opens = stamp(r.try_get("opens_at")?)?;
        let closes = stamp(r.try_get("closes_at")?)?;
        let published = r
            .try_get::<Option<&str>, _>("published_at")?
            .map(instant)
            .transpose()?;
        let &(extra, own) = times.get(&revision).ok_or(INVALID)?;
        let personal = deadline(closes, own)?;
        let end = if !staff {
            personal
        } else if published.is_some() {
            deadline(closes, extra)?
        } else {
            closes
        };
        result.push(Paper {
            revision,
            title: r.try_get("title")?,
            opens,
            closes,
            deadline: end,
            personal,
            threshold: r.try_get("pass_percent")?,
            second: r.try_get("second_reviewer_required")?,
            published,
            questions: r
                .try_get::<Option<&str>, _>("questions")?
                .map(decode)
                .transpose()?
                .unwrap_or_default(),
        });
    }
    Ok(result)
}
pub(super) async fn read(db: &mut PgConnection, p: Read) -> Result<Value> {
    let a = access(db, &p.p_run_id).await?;
    if p.p_learner_id.is_some() && !a.staff {
        return Err(DENIED);
    }
    check((0..=1000000).contains(&p.p_offset) && p.p_revision.is_none_or(|n| n > 0))?;
    let at = jiff::Timestamp::now();
    let versions = papers(db, a.staff).await?;
    let list: Vec<_> = versions
        .iter()
        .map(|e| json!({"revision":e.revision,"title":e.title,"published_at":e.published}))
        .collect();
    let head = a.staff.then(|| versions.first().map_or(0, |e| e.revision));
    let mut result = json!({"now":utc(at),"staff":a.staff,"can_write":a.writable,"can_author":a.writable&&(a.manager||(a.internal&&a.staff)),
 "head_revision":head,"versions":list,"exam":null,"time_allowances":null,"submissions":[],"has_more":false,"attempt":null,"review":null});
    let selected = if let Some(n) = p.p_revision {
        versions.iter().find(|e| e.revision == n)
    } else if a.staff {
        versions.first()
    } else {
        versions
            .iter()
            .find(|e| (e.opens..e.personal).contains(&at))
            .or_else(|| versions.first())
    };
    let Some(e) = selected else {
        return Ok(result);
    };
    result["exam"] = json!({"revision":e.revision,"title":e.title,"opens_at":utc(e.opens),"closes_at":utc(e.closes),
 "deadline":utc(e.deadline),"pass_percent":e.threshold,"second_reviewer_required":e.second,"published_at":e.published,
 "questions":if a.staff||at>=e.opens{&e.questions}else{&Value::Null}});
    if a.staff && e.published.is_some() {
        let (rows, more) = submissions(db, e, p.p_offset, a.writable && at >= e.deadline).await?;
        result["submissions"] = rows;
        result["has_more"] = json!(more);
        if a.writable && a.manager && at < e.opens {
            result["time_allowances"] = options(db, e.revision, p.p_offset).await?;
        }
    }
    let learner = if a.staff {
        p.p_learner_id
            .as_deref()
            .map(id)
            .transpose()?
            .filter(|u| *u != a.actor)
    } else if at >= e.opens {
        Some(a.actor.clone())
    } else {
        None
    };
    if let Some(user) = learner {
        let entry=sqlx::query("select t.revision,t.answers::text,t.submitted_at::text from private.assessment_text_attempts t
 where t.exam_revision=$1 and t.learner_id=$2::text::uuid")
 .bind(e.revision).bind(&user).fetch_optional(&mut *db).await?;
        if let Some(r) = entry {
            result["attempt"] = json!({"revision":r.try_get::<i32,_>("revision")?,"answers":decode(r.try_get("answers")?)?,
 "submitted_at":r.try_get::<Option<&str>,_>("submitted_at")?.map(instant).transpose()?});
            if let Some(r) = reviews(db, e.revision, std::slice::from_ref(&user))
                .await?
                .remove(&user)
            {
                let revision: i32 = r.try_get("revision")?;
                let points = decode(r.try_get("points")?)?;
                let score: i64 = points
                    .as_array()
                    .ok_or(INVALID)?
                    .iter()
                    .map(|n| n.as_i64().ok_or(INVALID))
                    .sum::<Result<_>>()?;
                let max: i64 = e
                    .questions
                    .as_array()
                    .ok_or(INVALID)?
                    .iter()
                    .map(|n| n["max_points"].as_i64().ok_or(INVALID))
                    .sum::<Result<_>>()?;
                result["review"] = json!({"revision":revision,"points":points,"feedback":r.try_get::<&str,_>("feedback")?,
 "released_at":r.try_get::<Option<&str>,_>("released_at")?.map(instant).transpose()?,"score":score,"max_points":max,"passed":score*100>=max*i64::from(e.threshold)});
                if a.staff {
                    result["review"]["can_release"] = json!(
                        a.writable
                            && (!e.second
                                || !r.try_get::<Option<bool>, _>("mine")?.unwrap_or_default())
                    );
                }
            }
        }
    }
    Ok(result)
}
// Page attempts first. Only the current permitted review can supply feedback.
async fn reviews(
    db: &mut PgConnection,
    exam: i32,
    users: &[String],
) -> Result<std::collections::HashMap<String, sqlx::postgres::PgRow>> {
    let mut result = std::collections::HashMap::new();
    if users.is_empty() {
        return Ok(result);
    }
    let versions=super::super::ordered_rows::first(db,sqlx::query(
        "select learner_id::text,revision from private.assessment_review_versions where exam_revision=$1 and learner_id=any($2::text[]::uuid[]) order by learner_id,revision desc"
    ).bind(exam).bind(users)).await?;
    if versions.is_empty() {
        return Ok(result);
    }
    let mut ids = Vec::<String>::new();
    let mut heads = Vec::<i32>::new();
    for row in versions {
        ids.push(row.try_get(0)?);
        heads.push(row.try_get(1)?);
    }
    let rows=sqlx::query("select r.learner_id::text,r.revision,r.points::text,r.feedback,r.released_at::text,r.mine
 from private.assessment_review_current r join unnest($2::text[]::uuid[],$3::int[]) as chosen(learner_id,revision)
 using(learner_id,revision) where r.exam_revision=$1").bind(exam).bind(&ids).bind(heads).fetch_all(db).await?;
    for row in rows {
        if result.insert(row.try_get("learner_id")?, row).is_some() {
            return Err(INVALID);
        }
    }
    if result.len() != ids.len() {
        return Err(CONFLICT);
    }
    Ok(result)
}
async fn submissions(
    db: &mut PgConnection,
    e: &Paper,
    offset: i32,
    import: bool,
) -> Result<(Value, bool)> {
    let rows=sqlx::query("select t.learner_id::text,t.display_name,t.submitted_at::text,t.eligible
 from private.assessment_text_attempts t
 where t.exam_revision=$1 and t.learner_id<>auth.uid() and t.submitted_at is not null order by t.learner_id offset $2 limit 26")
 .bind(e.revision).bind(offset).fetch_all(&mut *db).await?;
    let ids = rows
        .iter()
        .take(25)
        .map(|row| row.try_get::<String, _>("learner_id"))
        .collect::<std::result::Result<Vec<_>, _>>()?;
    let current = reviews(db, e.revision, &ids).await?;
    let mut list = Vec::new();
    for (row, id) in rows.iter().zip(&ids) {
        let review = current.get(id);
        let revision = review
            .map(|r| r.try_get::<i32, _>("revision"))
            .transpose()?;
        let released = review
            .map(|r| r.try_get::<Option<&str>, _>("released_at"))
            .transpose()?
            .flatten()
            .is_some();
        let state = if released {
            "released"
        } else if revision.is_some() {
            "draft"
        } else {
            "ungraded"
        };
        let draft = if import && !released && row.try_get::<bool, _>("eligible")? {
            json!({"revision":revision.unwrap_or_default(),"points":review.map(|r| r.try_get::<Option<&str>,_>("points")).transpose()?.flatten().map(decode).transpose()?})
        } else {
            Value::Null
        };
        list.push(json!({"learner_id":row.try_get::<&str,_>("learner_id")?,"name":row.try_get::<&str,_>("display_name")?,
 "submitted_at":instant(row.try_get("submitted_at")?)?,"review_state":state,"import_draft":draft}));
    }
    Ok((Value::Array(list), rows.len() > 25))
}
async fn options(db: &mut PgConnection, revision: i32, offset: i32) -> Result<Value> {
    let rows=sqlx::query_as::<_,(String,String)>("select user_id::text,display_name from private.assessment_text_roster where eligible and status='enrolled' order by display_name,user_id limit 26 offset $1")
 .bind(offset).fetch_all(&mut *db).await?;
    let keys = rows
        .iter()
        .take(25)
        .map(|(id, _)| id.clone())
        .collect::<Vec<_>>();
    let heads = times(db, &[revision], Some(&keys)).await?;
    let mut list = Vec::new();
    for (id, name) in rows.iter().take(25) {
        let specific = heads.overrides.get(&revision).and_then(|p| p.get(id));
        let minutes = specific.or_else(|| heads.base.get(id)).map_or(0, |h| h.1);
        list.push(json!({"learner_id":id,"name":name,"revision":specific.map_or(0,|h|h.0),"extra_minutes":minutes}));
    }
    Ok(json!({"rows":list,"has_more":rows.len()>25}))
}
