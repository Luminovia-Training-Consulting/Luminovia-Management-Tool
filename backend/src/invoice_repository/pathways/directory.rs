mod wire_read_dao;
use super::*;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Query {
    p_program_id: Option<String>,
    p_organisation_id: Option<String>,
    p_search: Option<String>,
}
pub(super) async fn read(db: &mut PgConnection, q: Query) -> Result<Value> {
    let pid = q.p_program_id.as_deref().map(id).transpose()?;
    let org = q.p_organisation_id.as_deref().map(id).transpose()?;
    scope(db, pid.as_deref().unwrap_or_default(), "", "").await?;
    let a = actor(db).await?;
    let writable = flag(&a, "writable")?;
    let term = search(q.p_search.as_deref().unwrap_or_default())?;
    let mut company = org.clone();
    let mut detail = Value::Null;
    let mut candidates = Vec::new();
    let mut manager = false;
    if pid.is_some() {
        let p = selected(db).await?;
        let owner = text(&p, "organisation_id")?;
        if org.as_ref().is_some_and(|o| o != &owner) {
            return Err(DENIED);
        }
        company = Some(owner);
        manager = flag(&p, "manager")?;
        if !manager && !flag(&p, "learner")? {
            return Err(DENIED);
        }
        detail = describe(db, &p, &a, &term).await?;
        if manager && writable && !flag(&p, "archived")? {
            for r in wire_read_dao::candidates(db, &term).await? {
                candidates.push(json!({"id":text(&r,"id")?,"name":text(&r,"display_name")?,"reference":optional(&r,"reference")?}));
            }
        }
    } else if let Some(o) = &org {
        manager = wire_read_dao::manager(db, o).await?;
        if !manager {
            return Err(DENIED);
        }
    }
    let mut programs = Vec::new();
    for r in wire_read_dao::programs(db, org).await? {
        programs.push(json!({"id":text(&r,"id")?,"title":text(&r,"title")?,"organisation_name":text(&r,"name")?,"archived":flag(&r,"archived")?}));
    }
    let mut organisations = Vec::new();
    if writable {
        for r in wire_read_dao::organisations(db).await? {
            organisations.push(json!({"id":text(&r,"id")?,"name":text(&r,"name")?}));
        }
    }
    let mut courses = Vec::new();
    if manager && writable {
        use crate::invoice_repository::{amendments, period};
        // Include all ties at the page boundary before ordering by start.
        let runs = period::bounded(
            sqlx::query(
                "select id::text,title from (
            select r.id,r.title from private.paths_runs_v2 r
            where organisation_id=$1::text::uuid and strpos(lower(title),$2)>0
            order by title fetch first 100 rows with ties
        ) page order by title,page.id limit 50001",
            )
            .bind(company)
            .bind(term)
            .fetch_all(&mut *db)
            .await?,
        )?;
        let ids = runs
            .iter()
            .map(|r| r.try_get::<&str, _>("id"))
            .collect::<std::result::Result<Vec<_>, _>>()?;
        let first = period::earliest(db, amendments::PATH_STARTS, ids).await?;
        let mut ranked = Vec::with_capacity(runs.len());
        let mut group = 0;
        for row in &runs {
            let id: &str = row.try_get("id")?;
            let title: &str = row.try_get("title")?;
            if ranked.last().is_some_and(|(_, _, _, prev)| *prev != title) {
                group += 1;
            }
            ranked.push((group, first.get(id).copied(), id, title));
        }
        ranked.sort_unstable_by_key(|&(group, at, id, _)| (group, at.is_none(), at, id));
        for (_, at, id, title) in ranked.into_iter().take(100) {
            courses.push(json!({"id":id,"title":title,"starts_at":at.map(period::utc)}));
        }
    }
    Ok(
        json!({"programs":programs,"organisations":organisations,"courses":courses,"candidates":candidates,"detail":detail,"writable":writable}),
    )
}
async fn describe(db: &mut PgConnection, p: &PgRow, a: &PgRow, term: &str) -> Result<Value> {
    let manager = flag(p, "manager")?;
    let learner = flag(p, "learner")?;
    let writable = flag(a, "writable")?;
    let staff = flag(a, "staff")?;
    let def = curriculum(db).await?;
    let own = text(a, "id")?;
    let mut detail = json!({"id":text(p,"id")?,"organisation_id":text(p,"organisation_id")?,
 "title":text(p,"title")?,"description":text(p,"description")?,"sequential":flag(p,"sequential")?,
 "version":p.try_get::<i32,_>("version")?,"archived":flag(p,"archived")?,"manage":manager,
 "can_manage_path_exceptions":manager&&writable&&staff,"can_read_grades":manager&&staff,
 "can_write":manager&&writable,"can_edit":manager&&writable&&!has_members(db).await?,
 "steps":null,"path_rules":null,"curriculum":def,"progress":null,"learner_name":null,
 "organisation_name":text(p,"name")?,"classes":null,"roster":null});
    let mut people = Vec::new();
    let mut roster = Vec::new();
    if manager {
        detail["path_rules"] = parse(&text(p, "path_rules")?)?;
        let mut steps = Vec::new();
        for r in crate::invoice_repository::projection_dao::paths_steps_by_course_id()
            .row_all(&mut *db)
            .await?
        {
            steps.push(json!({"course_id":optional(&r,"course_id")?,"title":text(&r,"title")?}));
        }
        if !steps.is_empty() {
            detail["steps"] = Value::Array(steps)
        }
        if writable {
            let mut classes = Vec::new();
            for r in sorted_classes(db).await? {
                classes.push(json!({"id":text(&r,"id")?,"name":text(&r,"name")?}));
            }
            detail["classes"] = Value::Array(classes);
        }
        for r in wire_read_dao::members(db, term).await? {
            let place = if writable && optional(&r, "status")?.as_deref() == Some("active") {
                json!({"class_id":optional(&r,"class_id")?,"version":r.try_get::<i32,_>("version")?})
            } else {
                Value::Null
            };
            let user = text(&r, "user_id")?;
            roster.push(json!({"id":user,"name":text(&r,"display_name")?,"active":flag(&r,"active")?,"placement":place}));
            people.push(user);
        }
    }
    if learner && !people.contains(&own) {
        people.push(own.clone())
    }
    let mut progress = progress::read(db, p, &def, &people).await?;
    if learner {
        detail["learner_name"] = json!(text(a, "display_name")?);
        detail["progress"] = progress.get(&own).ok_or(INVALID)?.clone();
    }
    if manager {
        for (row, key) in roster.iter_mut().zip(people) {
            row["progress"] = progress.remove(&key).ok_or(INVALID)?
        }
        detail["roster"] = Value::Array(roster);
    }
    Ok(detail)
}

pub(super) async fn sorted_classes(db: &mut PgConnection) -> Result<Vec<PgRow>> {
    let rows = crate::invoice_repository::projection_dao::paths_classes()
        .row_all(db)
        .await?;
    crate::invoice_repository::text_case::named(rows)
}
