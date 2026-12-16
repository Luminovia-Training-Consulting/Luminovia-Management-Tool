use super::*;
use crate::invoice_repository::builder::{statement, uuid};
use sea_query::{Expr, ExprTrait, Query};

fn optional_uuid(value: Option<&str>) -> Expr {
    Expr::val(value.map(str::to_owned))
        .cast_as("text")
        .cast_as("uuid")
}
use crate::invoice_repository::{period as clock, request_keys};

enum Origin<'a> {
    Invitation(&'a str),
    Link(&'a str),
}

// The worker view binds the organisation and user to a single reservation.
// Preserve the locked version even for no-op and pending-link decisions.
struct Membership {
    status: String,
    class_id: Option<String>,
    version: i32,
}

impl Membership {
    async fn lock(db: &mut PgConnection) -> Result<Option<Self>> {
        let current = crate::invoice_repository::projection_dao::identity_membership()
            .record_optional::<(String, Option<String>, i32)>(db)
            .await?;
        Ok(current.map(|(status, class_id, version)| Self {
            status,
            class_id,
            version,
        }))
    }

    async fn change_class(&self, db: &mut PgConnection, class_id: Option<&str>) -> Result<()> {
        let next = self.version.checked_add(1).ok_or(CONFLICT)?;
        let (sql, args) = statement(
            Query::update()
                .table(("private", "identity_membership"))
                .value("class_id", optional_uuid(class_id))
                .value("version", next)
                .and_where(Expr::col("version").eq(self.version))
                .returning(Query::returning().column("version")),
        );
        let stored = sqlx::query_scalar_with::<_, i32, _>(sql, args)
            .fetch_optional(db)
            .await?;
        if stored != Some(next) {
            return Err(CONFLICT);
        }
        Ok(())
    }
}

async fn pending(
    db: &mut PgConnection,
    previous: Option<&Membership>,
    actor: &str,
    user: &str,
    org: &str,
    class_id: Option<&str>,
    origin: Origin<'_>,
) -> Result<()> {
    let (invite, link) = match origin {
        Origin::Invitation(id) => (Some(id), None),
        Origin::Link(id) => (None, Some(id)),
    };
    let (next, stored) = if let Some(row) = previous {
        let next = row.version.checked_add(1).ok_or(CONFLICT)?;
        let (sql, args) = statement(
            Query::update()
                .table(("private", "identity_membership"))
                .value("status", Expr::Constant("pending".into()))
                .value("invitation_id", optional_uuid(invite))
                .value("link_request_id", optional_uuid(link))
                .value("invited_by", uuid(actor))
                .value("class_id", optional_uuid(class_id))
                .value("joined_at", Expr::Constant(sea_query::Value::String(None)))
                .value("removed_at", Expr::Constant(sea_query::Value::String(None)))
                .value("version", next)
                .and_where(Expr::col("version").eq(row.version))
                .returning(Query::returning().column("version")),
        );
        let stored = sqlx::query_scalar_with::<_, i32, _>(sql, args)
            .fetch_optional(db)
            .await?;
        (next, stored)
    } else {
        let (sql, args) = statement(
            Query::insert()
                .into_table(("private", "identity_membership"))
                .columns([
                    "organisation_id",
                    "user_id",
                    "status",
                    "invitation_id",
                    "link_request_id",
                    "invited_by",
                    "class_id",
                    "version",
                ])
                .values_panic([
                    uuid(org),
                    uuid(user),
                    Expr::Constant("pending".into()),
                    optional_uuid(invite),
                    optional_uuid(link),
                    uuid(actor),
                    optional_uuid(class_id),
                    Expr::Constant(1.into()),
                ])
                .returning(Query::returning().column("version")),
        );
        let stored = sqlx::query_scalar_with::<_, i32, _>(sql, args)
            .fetch_optional(db)
            .await?;
        (1, stored)
    };
    if stored != Some(next) {
        return Err(CONFLICT);
    }
    Ok(())
}

pub(super) async fn invited(
    db: &mut PgConnection,
    actor: &str,
    user: &str,
    org: &str,
    invitation: &str,
) -> Result<()> {
    let dispatch = crate::invoice_repository::projection_dao::identity_dispatch()
        .row_all(&mut *db)
        .await?;
    let [d] = dispatch.as_slice() else {
        return Err(DENIED);
    };
    let class_id = d.try_get::<Option<&str>, _>("class_id")?;
    if d.try_get::<&str, _>("organisation_id")? != org
        || (d.try_get::<bool, _>("delivery_class_bound")? && class_id.is_none())
    {
        return Err(DENIED);
    }
    class(db, class_id).await?;
    let current = Membership::lock(db).await?;
    if current.as_ref().is_none_or(|m| m.status == "removed") {
        pending(
            db,
            current.as_ref(),
            actor,
            user,
            org,
            class_id,
            Origin::Invitation(invitation),
        )
        .await?;
    }
    Ok(())
}

const INVITATION_WINDOW: i64 = 14 * 86_400;

fn after(value: Option<&str>, cutoff: jiff::Timestamp) -> Result<bool> {
    match value {
        None | Some("-infinity") => Ok(false),
        Some("infinity") => Ok(true),
        Some(value) => Ok(clock::stamp(value)? > cutoff),
    }
}

// The membership is already locked. Its primary key and the two optional
// foreign keys select at most one pair of invitation and link facts.
async fn keep_pending(db: &mut PgConnection, at: jiff::Timestamp) -> Result<bool> {
    let Some(row) = crate::invoice_repository::projection_dao::identity_pending()
        .row_optional(db)
        .await?
    else {
        return Ok(false);
    };
    let sent = row.try_get::<Option<&str>, _>("invitation_status")? == Some("sent");
    let linked = row.try_get::<Option<&str>, _>("link_status")? == Some("pending");
    Ok((sent
        && after(
            row.try_get("created_at")?,
            clock::shift(at, -INVITATION_WINDOW)?,
        )?)
        || (linked && after(row.try_get("expires_at")?, at)?))
}

pub(super) async fn managed(
    db: &mut PgConnection,
    actor: &str,
    user: &str,
    org: &str,
    class_id: Option<&str>,
) -> Result<()> {
    crate::invoice_repository::context_dao::Lock::key(format!("participant-membership:{}", user))
        .acquire(&mut *db)
        .await?;
    platform(db).await?;
    class(db, class_id).await?;
    let current = Membership::lock(db).await?;
    let at = jiff::Timestamp::now();
    let keep = match current.as_ref().map(|m| m.status.as_str()) {
        Some("active") => true,
        Some("pending") => keep_pending(db, at).await?,
        _ => false,
    };
    if keep {
        let member = current.as_ref().ok_or(INVALID)?;
        if member.class_id.as_deref() == class_id {
            return Ok(());
        }
        member.change_class(db, class_id).await?;
    } else {
        let link:String=sqlx::query_scalar(
          "insert into private.identity_link(organisation_id,requested_by,request_id,luminovia_user_id,target_user_id,status,expires_at)
           select $1::text::uuid,$2::text::uuid,$5::text::uuid,luminovia_user_id,id,'pending',$4::text::timestamptz
           from private.identity_profile where id=$3::text::uuid and active returning id::text")
           .bind(org).bind(actor).bind(user).bind(clock::deadline(at, INVITATION_WINDOW)?)
           .bind(request_keys::fresh()?).fetch_optional(&mut *db).await?.ok_or(DENIED)?;
        pending(
            db,
            current.as_ref(),
            actor,
            user,
            org,
            class_id,
            Origin::Link(&link),
        )
        .await?;
    }
    audit(
        db,
        actor,
        "company.participant_placement_saved",
        org,
        json!({"user_id":user,"class_id":class_id}),
    )
    .await
}

pub(super) async fn academy(
    db: &mut PgConnection,
    actor: &str,
    user: &str,
    org: &str,
    creation: &str,
) -> Result<()> {
    company(db).await?;
    let joined = jiff::Timestamp::now();
    let link:String=sqlx::query_scalar("insert into private.identity_link(organisation_id,requested_by,request_id,luminovia_user_id,target_user_id,status,expires_at)
 select $1::text::uuid,$2::text::uuid,$3::text::uuid,luminovia_user_id,id,'accepted',$5::text::timestamptz from private.identity_profile where id=$4::text::uuid and active returning id::text")
 .bind(org).bind(actor).bind(creation).bind(user).bind(clock::deadline(joined,7*86400)?).fetch_optional(&mut *db).await?.ok_or(DENIED)?;
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", "identity_membership"))
            .columns([
                "organisation_id",
                "user_id",
                "status",
                "link_request_id",
                "invited_by",
                "joined_at",
            ])
            .values_panic([
                uuid(org),
                uuid(user),
                Expr::Constant("active".into()),
                uuid(&link),
                uuid(actor),
                Expr::val(clock::utc(joined))
                    .cast_as("text")
                    .cast_as("timestamptz"),
            ]),
    );
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}
