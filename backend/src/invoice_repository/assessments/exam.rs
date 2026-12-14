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
async fn deadlines(
    db: &mut PgConnection,
    revisions: &[i32],
) -> Result<std::collections::HashMap<i32, (i32, i32)>> {
    let mut defaults = Allowances::default();
    {
        let mut people=sqlx::query_as::<_,(i32,bool)>("select extra::int,user_id=auth.uid() from private.assessment_text_people where extra is not null").fetch(&mut *db);
        while let Some(row) = std::future::poll_fn(|cx| people.as_mut().poll_next(cx)).await {
            let (minutes, mine) = row?;
            defaults.add(minutes, mine);
        }
    }
    let mut result = revisions
        .iter()
        .map(|&r| (r, defaults.times()))
        .collect::<std::collections::HashMap<_, _>>();
    let mut overrides=sqlx::query_as::<_,(i32,Option<i32>,i32,bool)>(
        "select t.exam_revision,u.extra::int,t.extra_minutes::int,u.user_id=auth.uid()
        from private.assessment_text_extra t join private.assessment_text_people u on u.user_id=t.learner_id
        where t.exam_revision=any($1::int[]) and t.extra_minutes is not null order by t.exam_revision")
        .bind(revisions).fetch(db);
    let mut current = None;
    let mut active = Allowances::default();
    while let Some(row) = std::future::poll_fn(|cx| overrides.as_mut().poll_next(cx)).await {
        let (revision, base, minutes, mine) = row?;
        if current != Some(revision) {
            active.clone_from(&defaults);
            current = Some(revision);
        }
        active.replace(base, minutes, mine)?;
        result.insert(revision, active.times());
    }
    Ok(result)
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
        let entry=sqlx::query("select t.revision,t.answers::text,t.submitted_at::text,r.revision as grade,r.points::text,r.feedback,r.released_at::text,r.mine
 from private.assessment_text_attempts t left join private.assessment_text_review r using(exam_revision,learner_id)
 where t.exam_revision=$1 and t.learner_id=$2::text::uuid")
 .bind(e.revision).bind(user).fetch_optional(db).await?;
        if let Some(r) = entry {
            result["attempt"] = json!({"revision":r.try_get::<i32,_>("revision")?,"answers":decode(r.try_get("answers")?)?,
 "submitted_at":r.try_get::<Option<&str>,_>("submitted_at")?.map(instant).transpose()?});
            if let Some(revision) = r.try_get::<Option<i32>, _>("grade")? {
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
async fn submissions(
    db: &mut PgConnection,
    e: &Paper,
    offset: i32,
    import: bool,
) -> Result<(Value, bool)> {
    let rows=sqlx::query("select t.learner_id::text,t.display_name,t.submitted_at::text,t.eligible,r.revision,r.points::text,r.released_at is not null as released
 from private.assessment_text_attempts t left join private.assessment_text_review r using(exam_revision,learner_id)
 where t.exam_revision=$1 and t.learner_id<>auth.uid() and t.submitted_at is not null order by t.learner_id offset $2 limit 26")
 .bind(e.revision).bind(offset).fetch_all(db).await?;
    let mut list = Vec::new();
    for row in rows.iter().take(25) {
        let revision = row.try_get::<Option<i32>, _>("revision")?;
        let released: bool = row.try_get("released")?;
        let state = if released {
            "released"
        } else if revision.is_some() {
            "draft"
        } else {
            "ungraded"
        };
        let draft = if import && !released && row.try_get::<bool, _>("eligible")? {
            json!({"revision":revision.unwrap_or_default(),"points":row.try_get::<Option<&str>,_>("points")?.map(decode).transpose()?})
        } else {
            Value::Null
        };
        list.push(json!({"learner_id":row.try_get::<&str,_>("learner_id")?,"name":row.try_get::<&str,_>("display_name")?,
 "submitted_at":instant(row.try_get("submitted_at")?)?,"review_state":state,"import_draft":draft}));
    }
    Ok((Value::Array(list), rows.len() > 25))
}
async fn options(db: &mut PgConnection, revision: i32, offset: i32) -> Result<Value> {
    let rows=sqlx::query("select p.user_id::text,p.display_name,p.extra::int,t.revision,t.extra_minutes::int
 from private.assessment_text_people p left join private.assessment_text_extra t on t.learner_id=p.user_id and t.exam_revision=$1
 where p.eligible and p.status='enrolled' order by p.display_name,p.user_id limit 26 offset $2")
 .bind(revision).bind(offset).fetch_all(db).await?;
    let mut list = Vec::new();
    for row in rows.iter().take(25) {
        let minutes = row
            .try_get::<Option<i32>, _>("extra_minutes")?
            .or(row.try_get("extra")?)
            .unwrap_or_default();
        list.push(json!({"learner_id":row.try_get::<&str,_>("user_id")?,"name":row.try_get::<&str,_>("display_name")?,
 "revision":row.try_get::<Option<i32>,_>("revision")?.unwrap_or_default(),"extra_minutes":minutes}));
    }
    Ok(json!({"rows":list,"has_more":rows.len()>25}))
}
