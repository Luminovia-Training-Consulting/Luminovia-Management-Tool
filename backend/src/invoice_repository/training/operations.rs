use super::{
    BTreeMap, Companies, Context, HashMap, HashSet, PgConnection, ReadError, Row, Timestamp,
    Topics, Value, json, readiness, receipts, selected, stamp,
};

pub(super) struct Slot {
    pub start: Timestamp,
    pub end: Timestamp,
    pub raw_start: String,
    pub raw_end: String,
}
pub(super) struct Allocation {
    pub id: String,
    pub teacher: String,
    pub job: String,
    pub start: Timestamp,
    pub end: Timestamp,
    pub eligible: bool,
}
pub(super) struct Course {
    pub id: String,
    pub title: String,
    pub company: Option<String>,
    pub start: Timestamp,
    pub end: Timestamp,
    pub slots: BTreeMap<String, Slot>,
    pub bookings: Vec<Allocation>,
    pub minutes: receipts::Minutes,
    required: i128,
    assigned: i128,
}
#[derive(Default)]
struct Staffing {
    capacity: i64,
    assigned: i64,
}
type Courses = HashMap<String, Course>;
type Occupancy = HashMap<(String, Timestamp, Timestamp), HashSet<String>>;
pub(super) async fn schedules(
    db: &mut PgConnection,
    ids: &[String],
    courses: &mut Courses,
) -> Result<Occupancy, ReadError> {
    for row in selected(db, READ_SLOTS, ids).await? {
        let course = courses
            .get_mut(row.try_get::<&str, _>(0)?)
            .ok_or(ReadError::Invalid)?;
        let slot = Slot {
            start: stamp(row.try_get(2)?)?,
            end: stamp(row.try_get(3)?)?,
            raw_start: row.try_get(2)?,
            raw_end: row.try_get(3)?,
        };
        if course.slots.is_empty() {
            course.start = slot.start;
            course.end = slot.end;
        } else {
            course.start = course.start.min(slot.start);
            course.end = course.end.max(slot.end);
        }
        course.slots.insert(row.try_get(1)?, slot);
    }
    let mut claims = HashMap::<(String, Timestamp, Timestamp), HashSet<String>>::new();
    for row in selected(db, READ_ALLOCATIONS, ids).await? {
        let item = Allocation {
            id: row.try_get(1)?,
            teacher: row.try_get(2)?,
            job: row.try_get(3)?,
            start: stamp(row.try_get(4)?)?,
            end: stamp(row.try_get(5)?)?,
            eligible: row.try_get(6)?,
        };
        if item.eligible {
            claims
                .entry((item.job.clone(), item.start, item.end))
                .or_default()
                .insert(row.try_get(7)?);
        }
        courses
            .get_mut(row.try_get::<&str, _>(0)?)
            .ok_or(ReadError::Invalid)?
            .bookings
            .push(item);
    }

    Ok(claims)
}
impl Course {
    pub(super) fn empty(
        id: String,
        title: String,
        company: Option<String>,
        now: Timestamp,
    ) -> Self {
        Self {
            id,
            title,
            company,
            start: now,
            end: now,
            slots: BTreeMap::new(),
            bookings: vec![],
            minutes: receipts::Minutes::default(),
            required: 0,
            assigned: 0,
        }
    }
}

async fn collection(
    db: &mut PgConnection,
    ctx: &Context,
    clients: &mut Companies,
    topics: &mut Topics,
) -> Result<Courses, ReadError> {
    let rows = ctx.window(db, READ_RUNS).await?;
    let mut courses = Courses::new();
    for row in rows {
        let id: String = row.try_get(0)?;
        let company: Option<String> = row.try_get(2)?;
        if let (Some(org), Some(name)) = (&company, row.try_get::<Option<String>, _>(3)?) {
            clients.insert((name, org.clone()));
        }
        courses.insert(
            id.clone(),
            Course::empty(id, row.try_get(1)?, company, ctx.now),
        );
    }
    let mut ids: Vec<_> = courses.keys().cloned().collect();
    let mut matches = HashSet::new();
    for row in selected(db, READ_TOPICS, &ids).await? {
        let topic: String = row.try_get(1)?;
        if ctx.range.topic.as_ref() == Some(&topic) {
            matches.insert(row.try_get::<String, _>(0)?);
        }
        topics.insert((row.try_get(2)?, topic, row.try_get(3)?));
    }
    courses.retain(|id, c| {
        (ctx.range.topic.is_none() || matches.contains(id))
            && (ctx.range.company.is_none() || ctx.range.company == c.company)
    });
    ids.retain(|id| courses.contains_key(id));
    let claims = schedules(db, &ids, &mut courses).await?;
    let mut positions = HashMap::<String, Staffing>::new();
    for row in selected(db, READ_POSITIONS, &ids).await? {
        let Some(id) = row.try_get::<Option<String>, _>(2)? else {
            continue;
        };
        let Some(slot) = courses
            .get(row.try_get::<&str, _>(0)?)
            .and_then(|c| c.slots.get(&id))
        else {
            continue;
        };
        if slot.start != stamp(row.try_get(3)?)? || slot.end != stamp(row.try_get(4)?)? {
            continue;
        }
        let filled = claims
            .get(&(row.try_get(1)?, slot.start, slot.end))
            .map_or(0, |x| x.len() as i64);
        let cap: i64 = row.try_get(5)?;
        let pos = positions.entry(id).or_default();
        if !row.try_get::<bool, _>(6)? {
            pos.capacity += cap;
        }
        pos.assigned += filled.min(cap);
    }
    for course in courses.values_mut() {
        for (id, slot) in &course.slots {
            let start = slot.start.max(ctx.begin);
            let end = slot.end.min(ctx.end);
            if end <= start {
                continue;
            }
            let pos = positions.remove(id).unwrap_or_default();
            let required = pos.capacity.max(1);
            let assigned = pos.assigned.min(required);
            let duration = end.as_microsecond() - start.as_microsecond();
            course.required += i128::from(duration) * i128::from(required);
            course.assigned += i128::from(duration) * i128::from(assigned);
            course.minutes.add(duration, required, assigned)?;
        }
    }
    Ok(courses)
}
pub(super) async fn read(
    db: &mut PgConnection,
    ctx: &Context,
    clients: &mut Companies,
    topics: &mut Topics,
) -> Result<Value, ReadError> {
    let courses = collection(db, ctx, clients, topics).await?;
    let (mut upcoming, mut active, mut unstaffed, mut partial) = (0, 0, 0, 0);
    let (mut assigned, mut unassigned) = (0i128, 0i128);
    let mut imminent = vec![];
    for c in courses.values() {
        assigned += c.assigned;
        unassigned += c.required - c.assigned;
        if c.start >= ctx.now {
            upcoming += 1;
            if c.start.as_microsecond() - ctx.now.as_microsecond() < 3 * 86400 * 1_000_000 {
                imminent.push(c);
            }
        } else if c.end > ctx.now {
            active += 1;
        }
        if c.end > ctx.now {
            if c.assigned == 0 {
                unstaffed += 1;
            } else if c.assigned < c.required {
                partial += 1;
            }
        }
    }
    imminent.sort_unstable_by(|a, b| a.start.cmp(&b.start).then_with(|| a.id.cmp(&b.id)));
    imminent.truncate(100);
    let ids: Vec<_> = imminent.iter().map(|c| c.id.clone()).collect();
    let checks = readiness::load(db, &ids).await?;
    let history = receipts::History::load(db, &ids).await?;
    let mut issues = vec![];
    let mut attention = 0;
    for course in imminent {
        let mut reasons = checks
            .get(&course.id)
            .ok_or(ReadError::Invalid)?
            .issues(course, ctx.now)?;
        if course.assigned < course.required {
            reasons.insert("staffing", course.minutes.revision());
        }
        if !reasons.is_empty() {
            attention += 1;
        }
        for (code, revision) in reasons {
            issues.push(history.issue(course, code, &revision));
        }
    }
    let minutes = |micros: i128| ((micros + 300000) / 600000) as f64 / 100.;
    Ok(
        json!({"upcoming":upcoming,"active":active,"unstaffed":unstaffed,"partly_staffed":partial,
 "assigned_minutes":minutes(assigned),"unassigned_minutes":minutes(unassigned),"issues":issues,"attention":attention}),
    )
}

const READ_SLOTS: &str = "select run_id::text,id::text,starts_at::text,ends_at::text from private.training_slots where run_id=any($1::text[]::uuid[]) limit $2";
const READ_ALLOCATIONS:&str="select run_id::text,id::text,lecturer_id::text,job_id::text,starts_at::text,ends_at::text,teacher,claim_id::text
 from private.training_allocations where run_id=any($1::text[]::uuid[]) limit $2";
const READ_RUNS:&str="select r.id::text,r.title,r.organisation_id::text,r.name from private.training_runs r where exists(
 select from private.training_slots s where s.run_id=r.id and s.starts_at<$2::text::timestamptz and s.ends_at>$1::text::timestamptz) limit $3";
const READ_TOPICS: &str = "select run_id::text,id::text,label_de,label_en from private.training_topics where run_id=any($1::text[]::uuid[]) limit $2";
const READ_POSITIONS:&str="select run_id::text,id::text,course_session_id::text,starts_at::text,ends_at::text,capacity::bigint,cover
 from private.training_positions where run_id=any($1::text[]::uuid[]) limit $2";
