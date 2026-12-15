//! Course-to-class placement, including the read-only Academy grace period.
use super::*;
use crate::invoice_repository::period::{bounded, stamp};
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Key {
    p_course_id: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Set {
    p_course_id: String,
    p_class_id: Option<String>,
    p_new_name: Option<String>,
    p_expected_version: i32,
}
struct Placement {
    org: String,
    internal: bool,
    manager: bool,
    editable: bool,
    version: i32,
    current: Option<String>,
    name: Option<String>,
}
async fn load(db: &mut PgConnection, key: &str) -> Result<Placement> {
    let r=sqlx::query("select s.organisation_id::text,s.manager,s.client,s.edition,s.expires_at::text,c.version,c.class_id::text,c.name
 from private.placement_scope s left join private.placement_current c using(id) where s.id=$1::text::uuid")
 .bind(key).fetch_optional(db).await?.ok_or(DENIED)?;
    let manager = flag(&r, "manager")? || flag(&r, "client")?;
    let internal = text(&r, "edition")? == "internal";
    Ok(Placement {
        org: r.try_get("organisation_id")?,
        internal,
        manager,
        editable: manager && (internal || Timestamp::now() < stamp(text(&r, "expires_at")?)?),
        version: r.try_get::<Option<i32>, _>("version")?.unwrap_or_default(),
        current: r.try_get("class_id")?,
        name: r.try_get("name")?,
    })
}
async fn list(db: &mut PgConnection, org: &str) -> Result<Vec<Value>> {
    let rows=bounded(sqlx::query("select c.id::text,c.name from private.placement_classes c where organisation_id=$1::text::uuid limit 50001")
 .bind(org).fetch_all(&mut *db).await?)?;
    let rows = crate::invoice_repository::text_case::named(rows)?;
    rows.iter()
        .map(|r| Ok(json!({"id":text(r,"id")?,"name":text(r,"name")?})))
        .collect()
}
async fn render(db: &mut PgConnection, state: Placement) -> Result<Value> {
    let classes = if state.editable {
        list(db, &state.org).await?
    } else {
        vec![]
    };
    let mut courses = Vec::new();
    if state.manager
        && let Some(class) = &state.current
    {
        let rows=sqlx::query("select p.id::text,title from private.placement_peers p where class_id=$1::text::uuid and organisation_id=$2::text::uuid order by title,p.id limit 100").bind(class).bind(&state.org).fetch_all(db).await?;
        for r in &rows {
            courses.push(json!({"id":text(r,"id")?,"title":text(r,"title")?}));
        }
    }
    let current = state.current.map(|id| json!({"id":id,"name":state.name}));
    Ok(
        json!({"version":state.version,"current":current,"can_edit":state.editable,"classes":classes,"courses":courses}),
    )
}
pub(super) async fn options(db: &mut PgConnection, p: Key) -> Result<Value> {
    let state = load(db, &id(&p.p_course_id)?).await?;
    render(db, state).await
}
async fn lock(db: &mut PgConnection, key: &str) -> Result<Placement> {
    sqlx::query("select set_config('luminovia.placement_id',$1,true)")
        .bind(key)
        .execute(&mut *db)
        .await?;
    for q in [
        "select singleton from private.placement_write_identity for share",
        "select id from private.placement_write_run for update",
        "select id from private.placement_write_company for share",
        "select id from private.placement_write_actor for share",
    ] {
        sqlx::query(q)
            .fetch_optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
    }
    sqlx::query("select role from private.placement_write_roles order by role for share")
        .fetch_all(&mut *db)
        .await?;
    sqlx::query("select organisation_id from private.placement_write_member for share")
        .fetch_all(&mut *db)
        .await?;
    let s = load(db, key).await?;
    if !s.editable {
        return Err(DENIED);
    }
    if s.internal {
        sqlx::query("select enabled from private.placement_write_platform for share")
            .fetch_optional(db)
            .await?
            .ok_or(DENIED)?;
    }
    Ok(s)
}
pub(super) async fn set(db: &mut PgConnection, p: Set) -> Result<Value> {
    let key = id(&p.p_course_id)?;
    let mut target = p.p_class_id.as_deref().map(id).transpose()?;
    let name = p.p_new_name.as_deref().map(str::trim);
    if p.p_expected_version < 0
        || name.is_some_and(|s| {
            target.is_some()
                || s.is_empty()
                || s.chars().count() > 100
                || s.chars().any(char::is_control)
        })
    {
        return Err(BAD);
    }
    let s = lock(db, &key).await?;
    if let Some(label) = name {
        sqlx::query("select pg_advisory_xact_lock(hashtextextended('course-class:'||$1,0))")
            .bind(&s.org)
            .execute(&mut *db)
            .await?;
        let lower = label.to_lowercase();
        target = list(db, &s.org)
            .await?
            .into_iter()
            .find(|r| {
                r["name"]
                    .as_str()
                    .is_some_and(|v| v.to_lowercase() == lower)
            })
            .and_then(|r| r["id"].as_str().map(String::from));
    }
    if let Some(class) = &target {
        sqlx::query(
            "select id from private.placement_write_classes where id=$1::text::uuid for share",
        )
        .bind(class)
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    }
    if (name.is_none() || target.is_some()) && s.current == target {
        return render(db, s).await;
    }
    if p.p_expected_version != s.version {
        return Err(STALE);
    }
    let next = s.version.checked_add(1).ok_or(INVALID)?;
    if let Some(label) = name
        && target.is_none()
    {
        if crate::invoice_repository::quota::reached(
            db,
            sqlx::query("select 1 from private.placement_write_classes limit 1 offset $1"),
            100,
        )
        .await?
        {
            return Err(STALE);
        }
        target = Some(
            sqlx::query_scalar(
                crate::invoice_repository::business_activity::CREATED_PLACEMENT_WRITE_CLASSES,
            )
            .bind(&s.org)
            .bind(label)
            .fetch_one(&mut *db)
            .await?,
        );
    }
    if sqlx::query(
        crate::invoice_repository::business_activity::REVIEWED_UPDATED_PLACEMENT_WRITE_ASSIGNMENT,
    )
    .bind(&key)
    .bind(&target)
    .bind(next)
    .bind(s.version)
    .fetch_optional(&mut *db)
    .await?
    .is_none()
    {
        if s.version != 0 {
            return Err(STALE);
        }
        sqlx::query(
            crate::invoice_repository::business_activity::CREATED_PLACEMENT_WRITE_ASSIGNMENT,
        )
        .bind(&key)
        .bind(&s.org)
        .bind(&target)
        .bind(next)
        .execute(&mut *db)
        .await?;
    }
    let details = json!({"previous_class_id":s.current,"class_id":target});
    sqlx::query(crate::admin_activity::PLACEMENT_WRITE_AUDIT)
        .bind(&key)
        .bind(details.to_string())
        .execute(&mut *db)
        .await?;
    options(db, Key { p_course_id: key }).await
}
