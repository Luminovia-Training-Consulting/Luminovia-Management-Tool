//! Mark only the single, authorized insert. The caller has already checked
//! authoring rights, ownership and installation state on the command view.
use super::ReadError;
use sqlx::PgConnection;

pub(super) async fn origin(
    db: &mut PgConnection,
    company: Option<&str>,
) -> Result<&'static str, ReadError> {
    let (staff,member):(bool,bool)=sqlx::query_as(
        "select exists(select from private.reader_grants where permission in ('courses.manage','jobs.manage')),
         exists(select from private.dashboard_memberships where organisation_id=$1::text::uuid)"
    ).bind(company).fetch_one(&mut *db).await?;
    let value = if staff {
        "staff"
    } else if member {
        "company"
    } else {
        return Err(ReadError::Denied);
    };
    set_origin(db, value).await?;
    Ok(value)
}

pub(super) async fn set_origin(
    db: &mut PgConnection,
    value: &'static str,
) -> Result<(), ReadError> {
    sqlx::query("select set_config('luminovia.run_origin',$1,true)")
        .bind(value)
        .execute(db)
        .await?;
    Ok(())
}

pub(super) async fn inserted(db: &mut PgConnection) -> Result<(), ReadError> {
    sqlx::query("select set_config('luminovia.run_origin','',true)")
        .execute(db)
        .await?;
    Ok(())
}
