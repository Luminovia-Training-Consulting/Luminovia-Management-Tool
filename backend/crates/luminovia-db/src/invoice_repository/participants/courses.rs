use super::*;
use jiff::Timestamp;
use std::collections::BTreeMap;

fn default_size() -> i32 {
    30
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(
    feature = "ts-bindings",
    ts(rename = "CompanyParticipantOverviewInput")
)]
#[serde(deny_unknown_fields)]
pub(crate) struct Overview {
    p_organisation_id: String,
    p_user_id: String,
    #[serde(default = "default_size")]
    #[cfg_attr(feature = "ts-bindings", ts(as = "Option<i32>", optional))]
    p_limit: i32,
    #[serde(default)]
    #[cfg_attr(feature = "ts-bindings", ts(as = "Option<i32>", optional))]
    p_offset: i32,
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(
    feature = "ts-bindings",
    ts(rename = "CompanyParticipantAssignableCoursesInput")
)]
#[serde(deny_unknown_fields)]
pub(crate) struct Search {
    p_organisation_id: String,
    p_user_id: String,
    #[serde(default = "default_size")]
    #[cfg_attr(feature = "ts-bindings", ts(as = "Option<i32>", optional))]
    p_limit: i32,
    #[serde(default)]
    #[cfg_attr(feature = "ts-bindings", ts(as = "Option<i32>", optional))]
    p_offset: i32,
    #[serde(default)]
    #[cfg_attr(feature = "ts-bindings", ts(as = "Option<String>", optional))]
    p_search: String,
}
struct Course {
    title: String,
    zone: String,
    status: Option<String>,
    start: Option<Timestamp>,
    end: Option<Timestamp>,
    sessions: usize,
    present: usize,
    absent: usize,
    excused: usize,
}
impl Course {
    fn session(
        &mut self,
        from: Timestamp,
        to: Timestamp,
        register: Option<&str>,
        legacy: Option<&str>,
    ) {
        self.start = Some(self.start.map_or(from, |v| v.min(from)));
        self.end = Some(self.end.map_or(to, |v| v.max(to)));
        self.sessions += 1;
        match (register, legacy) {
            (Some("present"), _) | (None, Some("attended")) => self.present += 1,
            (Some("absent"), _) | (None, Some("absent")) => self.absent += 1,
            (Some("excused"), _) => self.excused += 1,
            _ => {}
        }
    }
    fn item(self, id: String, overview: bool) -> Value {
        let mut item = json!({"run_id":id,"title":self.title,"time_zone":self.zone,"starts_at":self.start.map(utc),"ends_at":self.end.map(utc)});
        if overview {
            item["status"] = json!(self.status);
            item["session_count"] = json!(self.sessions);
            item["present_count"] = json!(self.present);
            item["absent_count"] = json!(self.absent);
            item["excused_count"] = json!(self.excused);
        }
        item
    }
}
pub(super) async fn overview(db: &mut PgConnection, p: Overview) -> Result<Value> {
    load(db, p, None).await
}
pub(super) async fn available(db: &mut PgConnection, p: Search) -> Result<Value> {
    load(
        db,
        Overview {
            p_organisation_id: p.p_organisation_id,
            p_user_id: p.p_user_id,
            p_limit: p.p_limit,
            p_offset: p.p_offset,
        },
        Some(p.p_search),
    )
    .await
}
async fn load(db: &mut PgConnection, p: Overview, search: Option<String>) -> Result<Value> {
    target(db, &p.p_organisation_id, &p.p_user_id).await?;
    if !(1..=100).contains(&p.p_limit)
        || p.p_offset < 0
        || search
            .as_ref()
            .is_some_and(|s| s.chars().count() > 200 || s.contains('\0'))
    {
        return Err(BAD);
    }
    let overview = search.is_none();
    let needle = search.unwrap_or_default().trim_matches(' ').to_lowercase();
    let now = Timestamp::now();
    let mut courses = BTreeMap::new();
    let runs = bounded(dao::courses(db, overview).await?)?;
    for r in runs {
        let status = r.try_get::<Option<String>, _>("status")?;
        let title: String = r.try_get("title")?;
        if !overview
            && (matches!(status.as_deref(), Some("enrolled" | "completed"))
                || !(r.try_get::<bool, _>("published")? || r.try_get::<bool, _>("offered")?)
                || !title.to_lowercase().contains(&needle))
        {
            continue;
        }
        courses.insert(
            r.try_get::<String, _>("id")?,
            Course {
                title,
                zone: r.try_get("time_zone")?,
                status,
                start: None,
                end: None,
                sessions: 0,
                present: 0,
                absent: 0,
                excused: 0,
            },
        );
    }
    if courses.is_empty() {
        return Ok(page(Vec::new(), i64::from(p.p_limit)));
    }
    let sessions=bounded(crate::invoice_repository::projection_dao::participant_sessions_bounded_by_course_run_id_details(&courses.keys().cloned().collect::<Vec<_>>()).row_all(db).await?)?;
    for r in sessions {
        let course = courses
            .get_mut(r.try_get::<&str, _>("course_run_id")?)
            .ok_or(INVALID)?;
        course.session(
            stamp(r.try_get("starts_at")?)?,
            stamp(r.try_get("ends_at")?)?,
            r.try_get("register_status")?,
            r.try_get("state")?,
        );
    }
    let mut sorted: Vec<_> = courses
        .into_iter()
        .filter(|(_, c)| overview || c.start.is_some_and(|s| s > now))
        .collect();
    sorted.sort_by(|(aid, a), (bid, b)| {
        let chronological = a.start.cmp(&b.start);
        (if overview {
            chronological.reverse()
        } else {
            chronological
        })
        .then_with(|| aid.cmp(bid))
    });
    let items = sorted
        .into_iter()
        .skip(p.p_offset as usize)
        .take(p.p_limit as usize + 1)
        .map(|(id, course)| course.item(id, overview))
        .collect();
    Ok(page(items, i64::from(p.p_limit)))
}
