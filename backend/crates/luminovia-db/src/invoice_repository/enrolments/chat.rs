//! Keep independent manual access and unresolved chat membership provenance.
use super::*;
use sea_query::ExprTrait;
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
        crate::invoice_repository::mutation_dao::set_enrolment_origins(
            &mut *db,
            room,
            live && manual,
            live && unknown,
        )
        .await?;
    } else {
        crate::invoice_repository::insert_dao::enrol_write_origins(&mut *db, room, user, live)
            .await?;
    }
    if member.is_none() {
        crate::invoice_repository::insert_dao::enrol_write_members(db, room, user).await?;
    } else {
        crate::invoice_repository::mutation_dao::join_enrolment_room(db, room, at).await?;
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
    let rooms = dao::lock_rooms(db).await?;
    if rooms.is_empty() {
        return Ok(());
    }
    let at = jiff::Timestamp::now().to_string();
    if !matches!(mode, Mode::Active) && dao::claimed(db).await? {
        return Ok(());
    }
    let room_ids: Vec<&str> = rooms.iter().map(|(room, _)| room.as_str()).collect();
    let (members_sql, members_args) = crate::invoice_repository::builder::statement(
        sea_query::Query::select()
            .expr_as(
                crate::invoice_repository::builder::text("room_id"),
                "room_id",
            )
            .expr_as(sea_query::Expr::col("removed_at").is_null(), "live")
            .from(("private", "enrol_write_members"))
            .and_where(crate::invoice_repository::builder::uuid_set(
                "room_id", &room_ids,
            ))
            .order_by("room_id", sea_query::Order::Asc)
            .lock_exclusive(),
    );
    let mut members: std::collections::HashMap<String, bool> =
        sqlx::query_as_with::<_, (String, bool), _>(members_sql, members_args)
            .fetch_all(&mut *db)
            .await?
            .into_iter()
            .collect();

    let (origins_sql, origins_args) = crate::invoice_repository::builder::statement(
        sea_query::Query::select()
            .expr_as(
                crate::invoice_repository::builder::text("room_id"),
                "room_id",
            )
            .columns(["assignment", "manual", "unknown"])
            .from(("private", "enrol_write_origins"))
            .and_where(crate::invoice_repository::builder::uuid_set(
                "room_id", &room_ids,
            ))
            .order_by("room_id", sea_query::Order::Asc)
            .lock_exclusive(),
    );
    let mut origins_map: std::collections::HashMap<String, Origins> =
        sqlx::query_as_with::<_, (String, bool, bool, bool), _>(origins_sql, origins_args)
            .fetch_all(&mut *db)
            .await?
            .into_iter()
            .map(|(room_id, assignment, manual, unknown)| (room_id, (assignment, manual, unknown)))
            .collect();

    for (room, owner) in rooms {
        let member = members.remove(&room);
        let origins = origins_map.remove(&room);
        if matches!(mode, Mode::Active) {
            grant(db, &room, user, member, origins, &at).await?;
        } else if member == Some(true) && release(mode, owner.as_deref() == Some(user), origins)? {
            crate::invoice_repository::mutation_dao::leave_enrolment_room(&mut *db, &room, &at)
                .await?;
            crate::invoice_repository::mutation_dao::release_enrolment_origin(&mut *db, &room)
                .await?;
        }
    }
    Ok(())
}
