//! Serialize pin changes with the same per-account lock as legacy callers.
//! A reorder must still match the whole visible list before swapping ranks.
use super::*;

#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "SetChatPinInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Pin {
    p_room_id: String,
    p_pinned: bool,
}

#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "ChatPinMoveDirection"))]
#[serde(rename_all = "lowercase")]
pub(crate) enum Direction {
    Up,
    Down,
}

#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "MoveChatPinInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Move {
    p_room_id: String,
    p_direction: Direction,
    p_expected_order: Vec<String>,
}

pub(super) async fn lock(db: &mut PgConnection) -> Result<()> {
    crate::invoice_repository::context_dao::Lock::actor("chat-pins:", "")
        .acquire(db)
        .await?;
    Ok(())
}

async fn order(db: &mut PgConnection) -> Result<Vec<String>> {
    bounded(dao::Rooms::Pinned.list(db).await?)
}

pub(super) async fn list(db: &mut PgConnection, _: Empty) -> Result<Value> {
    Ok(json!(order(db).await?))
}

pub(super) async fn set(db: &mut PgConnection, p: Pin) -> Result<Value> {
    let room = id(&p.p_room_id)?;
    lock(db).await?;
    let pinned: bool =
        crate::invoice_repository::projection_dao::messaging_write_pins_for_room_id(&room)
            .scalar_optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
    kind(db, &room).await?;
    if pinned && p.p_pinned {
        return Ok(Value::Null);
    }
    let rank = if p.p_pinned {
        let ranks = bounded(dao::ranks(db).await?)?;
        Some(
            ranks
                .into_iter()
                .max()
                .unwrap_or(0)
                .checked_add(1)
                .ok_or(INVALID)?,
        )
    } else {
        None
    };
    crate::invoice_repository::mutation_dao::update_messaging_write_pins(
        db, room, p.p_pinned, rank,
    )
    .await?
    .ok_or(DENIED)?;
    Ok(Value::Null)
}

pub(super) async fn reorder(db: &mut PgConnection, p: Move) -> Result<Value> {
    let room = id(&p.p_room_id)?;
    let expected = bounded(p.p_expected_order)?
        .iter()
        .map(|value| id(value))
        .collect::<Result<Vec<_>>>()?;
    lock(db).await?;
    let current = order(db).await?;
    if current != expected {
        return Err(ReadError::Conflict);
    }
    let index = current.iter().position(|v| v == &room).ok_or(DENIED)?;
    let next = match p.p_direction {
        Direction::Up => index.checked_sub(1).ok_or(BAD)?,
        Direction::Down => index + 1,
    };
    let neighbor = current.get(next).ok_or(BAD)?;
    let rows = dao::lock_pair(db, &room, neighbor).await?;
    kind(db, &room).await?;
    kind(db, neighbor).await?;
    let [(a, Some(rank_a)), (b, Some(rank_b))] = rows.as_slice() else {
        return Err(ReadError::Conflict);
    };
    if dao::swap(db, a, *rank_a, b, *rank_b).await? != 2 {
        return Err(ReadError::Conflict);
    }
    Ok(Value::Null)
}
