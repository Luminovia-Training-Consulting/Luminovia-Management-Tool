//! Sweep shared windows and bookings once per teacher. A minute covered by
//! multiple availability records counts once. Absences and bookings win.
use super::{
    BTreeMap, Context, Date, PgConnection, ReadError, Row, Timestamp, Value, json, midnight, stamp,
    utc,
};
type Events = BTreeMap<Timestamp, (i32, i32)>;
#[derive(Default)]
struct Schedule {
    events: Events,
}
impl Schedule {
    fn add(&mut self, from: Timestamp, to: Timestamp, available: bool) {
        let (a, b) = if available { (1, 0) } else { (0, 1) };
        let start = self.events.entry(from).or_default();
        start.0 += a;
        start.1 += b;
        let end = self.events.entry(to).or_default();
        end.0 -= a;
        end.1 -= b;
    }
    fn free(self) -> i64 {
        let (mut yes, mut no, mut last, mut total) = (0, 0, 0, 0);
        for (at, (a, b)) in self.events {
            if yes > 0 && no == 0 {
                total += at.as_microsecond() - last;
            }
            last = at.as_microsecond();
            yes += a;
            no += b;
        }
        total
    }
}
struct Week {
    day: Date,
    start: Timestamp,
    end: Timestamp,
    people: BTreeMap<String, Schedule>,
}
fn weeks(ctx: &Context) -> Result<Vec<Week>, ReadError> {
    let mut day = ctx.range.from;
    for _ in 0..day.weekday().to_monday_zero_offset() {
        day = day.yesterday().map_err(|_| ReadError::Invalid)?;
    }
    let mut weeks = vec![];
    while day < ctx.range.until {
        let mut next = day;
        for _ in 0..7 {
            next = next.tomorrow().map_err(|_| ReadError::Invalid)?;
        }
        weeks.push(Week {
            day,
            start: midnight(day, &ctx.zone)?.max(ctx.begin),
            end: midnight(next, &ctx.zone)?.min(ctx.end),
            people: BTreeMap::new(),
        });
        day = next;
    }
    Ok(weeks)
}
pub(super) async fn read(db: &mut PgConnection, ctx: &Context) -> Result<Value, ReadError> {
    let mut weeks = weeks(ctx)?;
    let mut absences = vec![];
    let mut available = super::HashSet::new();
    let (mut begin, mut until) = (ctx.end, ctx.begin);
    for row in ctx.window(db, READ_SHARES).await? {
        let who: &str = row.try_get(1)?;
        let start = stamp(row.try_get(3)?)?;
        let end = stamp(row.try_get(4)?)?;
        let kind: &str = row.try_get(5)?;
        if kind == "available" {
            if !available.contains(who) {
                available.insert(who.to_owned());
            }
            begin = begin.min(start.max(ctx.begin));
            until = until.max(end.min(ctx.end));
        }
        if kind == "unavailable" && end > ctx.now && absences.len() < 100 {
            absences.push(json!({"id":row.try_get::<&str,_>(0)?,"name":row.try_get::<&str,_>(2)?,"starts_at":utc(start),"ends_at":utc(end)}));
        }
        let first = weeks.partition_point(|week| week.end <= start);
        for week in weeks
            .iter_mut()
            .skip(first)
            .take_while(|week| week.start < end)
        {
            let schedule = week.people.entry(who.into()).or_default();
            schedule.add(
                start.max(week.start),
                end.min(week.end),
                kind == "available",
            );
        }
    }
    if !available.is_empty() {
        let teachers: Vec<_> = available.into_iter().collect();
        // Only bookings for teachers with availability can change a reported
        // capacity total; absence collection above remains independent.
        let rows = super::bounded(
            sqlx::query(READ_BOOKED)
                .bind(begin.to_string())
                .bind(until.to_string())
                .bind(&teachers)
                .bind(super::LIMIT)
                .fetch_all(&mut *db)
                .await?,
        )?;
        for row in rows {
            let who: &str = row.try_get(0)?;
            let start = stamp(row.try_get(1)?)?;
            let end = stamp(row.try_get(2)?)?;
            let first = weeks.partition_point(|week| week.end <= start);
            for week in weeks
                .iter_mut()
                .skip(first)
                .take_while(|week| week.start < end)
            {
                if let Some(s) = week.people.get_mut(who) {
                    s.add(start.max(week.start), end.min(week.end), false);
                }
            }
        }
    }
    let weeks:Vec<_>=weeks.into_iter().filter(|w|!w.people.is_empty()).map(|w|{
 let people=w.people.len();
 let free:i64=w.people.into_values().map(Schedule::free).sum();
 json!({"week":w.day.to_string(),"people":people,"free_minutes":((free+300000)/600000) as f64/100.})
 }).collect();
    Ok(json!({"weeks":weeks,"absences":absences}))
}

const READ_SHARES:&str="select id::text,user_id::text,display_name,starts_at::text,ends_at::text,kind::text
 from private.training_shares s where starts_at<$2::text::timestamptz and ends_at>$1::text::timestamptz order by s.starts_at,s.id limit $3";
const READ_BOOKED: &str =
    "select lecturer_id::text,starts_at::text,ends_at::text from private.training_booked
 where starts_at<$2::text::timestamptz and ends_at>$1::text::timestamptz
 and lecturer_id=any($3::text[]::uuid[]) limit $4";
