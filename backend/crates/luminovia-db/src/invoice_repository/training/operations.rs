pub(super) mod dao;

use super::{
    BTreeMap, Companies, Context, HashMap, HashSet, PgConnection, ReadError, Timestamp, Topics,
    Value, json, readiness, receipts, stamp,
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
pub(super) fn apply_schedules(
    slots: Vec<dao::SlotRow>,
    allocations: Vec<dao::AllocationRow>,
    courses: &mut Courses,
) -> Result<Occupancy, ReadError> {
    for (run, id, raw_start, raw_end) in slots {
        let course = courses.get_mut(&run).ok_or(ReadError::Invalid)?;
        let slot = Slot {
            start: stamp(&raw_start)?,
            end: stamp(&raw_end)?,
            raw_start,
            raw_end,
        };
        if course.slots.is_empty() {
            course.start = slot.start;
            course.end = slot.end;
        } else {
            course.start = course.start.min(slot.start);
            course.end = course.end.max(slot.end);
        }
        course.slots.insert(id, slot);
    }
    let mut claims = HashMap::<(String, Timestamp, Timestamp), HashSet<String>>::new();
    for row in allocations {
        let item = Allocation {
            id: row.id,
            teacher: row.teacher,
            job: row.job,
            start: stamp(&row.start)?,
            end: stamp(&row.end)?,
            eligible: row.eligible,
        };
        if item.eligible {
            claims
                .entry((item.job.clone(), item.start, item.end))
                .or_default()
                .insert(row.claim.ok_or(ReadError::Invalid)?);
        }
        courses
            .get_mut(&row.run)
            .ok_or(ReadError::Invalid)?
            .bookings
            .push(item);
    }

    Ok(claims)
}
pub(super) async fn schedules(
    db: &mut PgConnection,
    ids: &[String],
    courses: &mut Courses,
) -> Result<Occupancy, ReadError> {
    let (slots, allocations) = dao::schedules(db, ids).await?;
    apply_schedules(slots, allocations, courses)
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
    let mut courses = Courses::new();
    for (id, title, company, name) in dao::runs(db, ctx).await? {
        if let (Some(org), Some(name)) = (&company, name) {
            clients.insert((name, org.clone()));
        }
        courses.insert(id.clone(), Course::empty(id, title, company, ctx.now));
    }
    let mut ids: Vec<_> = courses.keys().cloned().collect();
    let mut matches = HashSet::new();
    for (run, topic, de, en) in dao::topics(db, &ids).await? {
        if ctx.range.topic.as_ref() == Some(&topic) {
            matches.insert(run);
        }
        topics.insert((de, topic, en));
    }
    courses.retain(|id, c| {
        (ctx.range.topic.is_none() || matches.contains(id))
            && (ctx.range.company.is_none() || ctx.range.company == c.company)
    });
    ids.retain(|id| courses.contains_key(id));
    let claims = schedules(db, &ids, &mut courses).await?;
    let mut positions = HashMap::<String, Staffing>::new();
    for (run, job, session, start, end, cap, cover) in dao::positions(db, &ids).await? {
        let Some(id) = session else { continue };
        let Some(slot) = courses.get(&run).and_then(|c| c.slots.get(&id)) else {
            continue;
        };
        if slot.start != stamp(&start)? || slot.end != stamp(&end)? {
            continue;
        }
        let filled = claims
            .get(&(job, slot.start, slot.end))
            .map_or(0, |x| x.len() as i64);
        let pos = positions.entry(id).or_default();
        if !cover {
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
        let Some(course_checks) = checks.get(&course.id) else {
            continue;
        };
        let Ok(mut reasons) = course_checks.issues(course, ctx.now) else {
            continue;
        };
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
