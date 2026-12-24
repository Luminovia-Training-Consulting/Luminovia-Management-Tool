//! Sweep shared windows and bookings once per teacher. A minute covered by
//! multiple availability records counts once. Absences and bookings win.
mod dao;
use super::{
    BTreeMap, Context, Date, PgConnection, ReadError, Timestamp, Value, json, midnight, utc,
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
    let mut dao = dao::CapacityDao(db);
    dao.shares(ctx.begin, ctx.end, |share| {
        let dao::Window {
            teacher: who,
            start,
            end,
        } = share.window;
        let kind = share.kind;
        if kind == "available" {
            if !available.contains(who) {
                available.insert(who.to_owned());
            }
            begin = begin.min(start.max(ctx.begin));
            until = until.max(end.min(ctx.end));
        }
        if kind == "unavailable" && end > ctx.now && absences.len() < 100 {
            absences.push(
                json!({"id":share.id,"name":share.name,"starts_at":utc(start),"ends_at":utc(end)}),
            );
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
    })
    .await?;
    if !available.is_empty() {
        let teachers: Vec<_> = available.into_iter().collect();
        // Only bookings for teachers with availability can change a reported
        // capacity total; absence collection above remains independent.
        dao.bookings(begin, until, &teachers, |booking| {
            let dao::Window {
                teacher: who,
                start,
                end,
            } = booking;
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
        })
        .await?;
    }
    let weeks: Vec<_> = weeks
        .into_iter()
        .filter(|w| !w.people.is_empty())
        .map(|w| {
            let people = w.people.len();
            let free: i64 = w.people.into_values().map(Schedule::free).sum();
            let minutes = ((free + 300_000) / 600_000) as f64 / 100.;
            json!({"week":w.day.to_string(),"people":people,"free_minutes":minutes})
        })
        .collect();
    Ok(json!({"weeks":weeks,"absences":absences}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn overlapping_shares_count_once_and_bookings_win_even_at_boundaries() {
        let at = |minute: i64| Timestamp::from_second(60 * minute).unwrap();
        let mut schedule = Schedule::default();
        for (start, end, available) in [
            (0, 60, true),
            (15, 75, true),
            (75, 90, true),
            (10, 20, false),
            (15, 25, false),
            (70, 100, false),
        ] {
            schedule.add(at(start), at(end), available);
        }
        assert_eq!(schedule.free(), 55 * 60_000_000);
    }
}
