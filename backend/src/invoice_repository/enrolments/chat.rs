//! Keep independent manual access and unresolved chat membership provenance.
use super::*;
type Origins = (bool, bool, bool);
async fn grant(
    db: &mut PgConnection,
    room: &str,
    user: &str,
    member: Option<bool>,
    prior: Option<Origins>,
    at: &str,
) -> Result<()> {
    let live = member == Some(true);
    if let Some((_, manual, unknown)) = prior {
        sqlx::query("update private.enrol_write_origins set assignment=true,manual=$2,unknown=$3 where room_id=$1::text::uuid")
 .bind(room).bind(live&&manual).bind(live&&unknown).execute(&mut *db).await?;
    } else {
        sqlx::query("insert into private.enrol_write_origins(room_id,user_id,assignment,unknown) values($1::text::uuid,$2::text::uuid,true,$3)")
 .bind(room).bind(user).bind(live).execute(&mut *db).await?;
    }
    if member.is_none() {
        sqlx::query("insert into private.enrol_write_members(room_id,user_id) values($1::text::uuid,$2::text::uuid)").bind(room).bind(user).execute(db).await?;
    } else {
        sqlx::query("update private.enrol_write_members set joined_at=$2::text::timestamptz,removed_at=null where room_id=$1::text::uuid").bind(room).bind(at).execute(db).await?;
    }
    Ok(())
}
#[derive(Clone, Copy)]
pub(super) enum Mode {
    Active,
    Removed,
    WithdrawInternal,
    WithdrawAcademy,
}
fn release(mode: Mode, owner: bool, origins: Option<Origins>) -> Result<bool> {
    match mode {
        Mode::Active => return Ok(false),
        Mode::Removed if !matches!(origins, Some((true, _, false))) => return Ok(false),
        Mode::WithdrawAcademy if owner || origins != Some((true, false, false)) => {
            return Ok(false);
        }
        _ => {}
    }
    match origins {
        Some((_, true, _)) => Ok(false),
        Some((true, false, false)) if !owner => Ok(true),
        // An unresolved membership needs a room manager decision. Aborting here
        // rolls back the status change and every earlier room update.
        _ => Err(STALE),
    }
}
pub(super) async fn sync(db: &mut PgConnection, user: &str, mode: Mode) -> Result<()> {
    let rooms: Vec<(String, Option<String>)> = sqlx::query_as(
        "select id::text,owner_id::text from private.enrol_write_rooms r order by r.id for update",
    )
    .fetch_all(&mut *db)
    .await?;
    if rooms.is_empty() {
        return Ok(());
    }
    let at = jiff::Timestamp::now().to_string();
    if !matches!(mode, Mode::Active)
        && sqlx::query_scalar::<_, bool>("select exists(select from private.enrol_claims)")
            .fetch_one(&mut *db)
            .await?
    {
        return Ok(());
    }
    for (room, owner) in rooms {
        let member:Option<bool>=sqlx::query_scalar("select removed_at is null from private.enrol_write_members where room_id=$1::text::uuid for update")
 .bind(&room).fetch_optional(&mut *db).await?;
        let origins:Option<Origins>=sqlx::query_as("select assignment,manual,unknown from private.enrol_write_origins where room_id=$1::text::uuid for update")
 .bind(&room).fetch_optional(&mut *db).await?;
        if matches!(mode, Mode::Active) {
            grant(db, &room, user, member, origins, &at).await?;
        } else if member == Some(true) && release(mode, owner.as_deref() == Some(user), origins)? {
            sqlx::query("update private.enrol_write_members set removed_at=$2::text::timestamptz where room_id=$1::text::uuid and removed_at is null").bind(&room).bind(&at).execute(&mut *db).await?;
            sqlx::query("update private.enrol_write_origins set assignment=false where room_id=$1::text::uuid").bind(&room).execute(&mut *db).await?;
        }
    }
    Ok(())
}
