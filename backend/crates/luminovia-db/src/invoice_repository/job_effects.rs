//! Mark only the single, authorized insert. The caller has already checked
//! authoring rights, ownership and installation state on the command view.
mod dao;
use super::ReadError;
use sqlx::PgConnection;

pub(super) async fn origin(
    db: &mut PgConnection,
    company: Option<&str>,
) -> Result<&'static str, ReadError> {
    let (staff, member) = dao::origin_rights(db, company).await?;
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
    local_context!(db, "run_origin" => value).await?;
    Ok(())
}

pub(super) async fn inserted(db: &mut PgConnection) -> Result<(), ReadError> {
    local_context!(db, "run_origin" => "").await?;
    Ok(())
}
