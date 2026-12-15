//! Serialize pin changes with the same per-account lock as legacy callers.
//! A reorder must still match the whole visible list before swapping ranks.
use super::*;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Pin {
    p_room_id: String,
    p_pinned: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum Direction {
    Up,
    Down,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Move {
    p_room_id: String,
    p_direction: Direction,
    p_expected_order: Vec<String>,
}

pub(super) async fn lock(db: &mut PgConnection) -> Result<()> {
    sqlx::query("select pg_advisory_xact_lock(hashtextextended('chat-pins:'||auth.uid()::text,0))")
        .execute(db)
        .await?;
    Ok(())
}

async fn order(db: &mut PgConnection) -> Result<Vec<String>> {
    bounded(
        sqlx::query_scalar(
            "select id::text from private.messaging_rooms where pinned order by pinned_rank,id limit $1",
        )
        .bind(LIMIT)
        .fetch_all(db)
        .await?,
    )
}

pub(super) async fn list(db: &mut PgConnection, _: Empty) -> Result<Value> {
    Ok(json!(order(db).await?))
}

pub(super) async fn set(db: &mut PgConnection, p: Pin) -> Result<Value> {
    let room = id(&p.p_room_id)?;
    lock(db).await?;
    let pinned: bool = sqlx::query_scalar(
        "select pinned from private.messaging_write_pins where room_id=$1::text::uuid for update",
    )
    .bind(&room)
    .fetch_optional(&mut *db)
    .await?
    .ok_or(DENIED)?;
    kind(db, &room).await?;
    if pinned && p.p_pinned {
        return Ok(Value::Null);
    }
    let rank = if p.p_pinned {
        let ranks: Vec<i64> = bounded(
            sqlx::query_scalar(
                "select pinned_rank::bigint from private.messaging_pin_ranks where pinned_rank is not null limit $1",
            )
            .bind(LIMIT)
            .fetch_all(&mut *db)
            .await?,
        )?;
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
    sqlx::query(
        "update private.messaging_write_pins set pinned=$2,pinned_rank=$3
         where room_id=$1::text::uuid returning room_id",
    )
    .bind(room)
    .bind(p.p_pinned)
    .bind(rank)
    .fetch_optional(db)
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
    let rows: Vec<(String, Option<i64>)> = sqlx::query_as(
        "select room_id::text,pinned_rank::bigint from private.messaging_write_pins
         where room_id in ($1::text::uuid,$2::text::uuid) and pinned order by room_id for update",
    )
    .bind(&room)
    .bind(neighbor)
    .fetch_all(&mut *db)
    .await?;
    kind(db, &room).await?;
    kind(db, neighbor).await?;
    let [(a, Some(rank_a)), (b, Some(rank_b))] = rows.as_slice() else {
        return Err(ReadError::Conflict);
    };
    let changed = sqlx::query(
        "update private.messaging_write_pins m set pinned_rank=v.rank
         from (values ($1::text::uuid,$2::bigint),($3::text::uuid,$4::bigint)) as v(id,rank)
         where m.room_id=v.id and m.pinned",
    )
    .bind(a)
    .bind(*rank_b)
    .bind(b)
    .bind(*rank_a)
    .execute(db)
    .await?;
    if changed.rows_affected() != 2 {
        return Err(ReadError::Conflict);
    }
    Ok(Value::Null)
}
