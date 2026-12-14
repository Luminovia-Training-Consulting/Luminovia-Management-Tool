use super::*;
use crate::invoice_repository::chat_effects::Hide as ArchiveHide;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Direct {
    p_user_id: String,
}

pub(super) async fn direct(db: &mut PgConnection, p: Direct) -> Result<Value> {
    let peer = id(&p.p_user_id)?;
    let actor: String = sqlx::query_scalar(
        "select auth.uid()::text where exists(select from private.messaging_contacts where id=$1::text::uuid)",
    ).bind(&peer).fetch_optional(&mut *db).await?.ok_or(DENIED)?;
    let pair = if actor < peer {
        format!("{actor}:{peer}")
    } else {
        format!("{peer}:{actor}")
    };
    sqlx::query("select set_config('luminovia.chat_pair',$1,true),set_config('luminovia.chat_peer',$2,true),
        pg_advisory_xact_lock(hashtextextended('dm:'||$1,0))")
        .bind(&pair).bind(&peer).execute(&mut *db).await?;
    let existing: Option<String> =
        sqlx::query_scalar("select id::text from private.messaging_write_dm where dm_key=$1")
            .bind(&pair)
            .fetch_optional(&mut *db)
            .await?;
    if let Some(room) = existing {
        return Ok(json!(room));
    }
    let room: String = sqlx::query_scalar(
        "insert into private.messaging_write_dm(kind,dm_key) values('dm',$1) returning id::text",
    )
    .bind(pair)
    .fetch_one(&mut *db)
    .await?;
    sqlx::query(
        "insert into private.messaging_write_pair(room_id,user_id)
        values($1::text::uuid,auth.uid()),($1::text::uuid,$2::text::uuid)",
    )
    .bind(&room)
    .bind(peer)
    .execute(db)
    .await?;
    Ok(json!(room))
}

pub(super) async fn general(db: &mut PgConnection, _: Empty) -> Result<Value> {
    let allowed: bool = sqlx::query_scalar(
        "select exists(select from private.reader_roles where role in ('owner','admin','lecturer','senior_lecturer'))",
    ).fetch_one(&mut *db).await?;
    if !allowed {
        return Err(DENIED);
    }
    sqlx::query("select pg_advisory_xact_lock(hashtextextended('chat-general',0))")
        .execute(&mut *db)
        .await?;
    let existing: Option<String> =
        sqlx::query_scalar("select id::text from private.messaging_write_general")
            .fetch_optional(&mut *db)
            .await?;
    let room: String = match existing {
        Some(id) => id,
        None => {
            sqlx::query_scalar(
                "insert into private.messaging_write_general(kind,title)
            values('general',$1) returning id::text",
            )
            .bind("Luminovia · Dozierende / Lecturers")
            .fetch_one(&mut *db)
            .await?
        }
    };
    let member = sqlx::query(
        "update private.messaging_write_lounge set removed_at=null where room_id=$1::text::uuid",
    )
    .bind(&room)
    .execute(&mut *db)
    .await?;
    if member.rows_affected() == 0 {
        sqlx::query("insert into private.messaging_write_lounge(room_id,user_id) values($1::text::uuid,auth.uid())")
            .bind(&room).execute(db).await?;
    }
    Ok(json!(room))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Settings {
    p_room_id: String,
    p_title: String,
    p_description: String,
    p_expected_version: i32,
}

pub(super) async fn settings(db: &mut PgConnection, p: Settings) -> Result<Value> {
    let room = id(&p.p_room_id)?;
    sqlx::query("select id from private.messaging_write_manager for share")
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    let current: i32 = sqlx::query_scalar(
        "select settings_version::int from private.messaging_write_settings where id=$1::text::uuid for update",
    ).bind(&room).fetch_optional(&mut *db).await?.ok_or(DENIED)?;
    let title = p.p_title.trim_matches(' ');
    if !(1..=120).contains(&title.chars().count())
        || p.p_description.chars().count() > 2000
        || title.contains('\0')
        || p.p_description.contains('\0')
    {
        return Err(BAD);
    }
    if current != p.p_expected_version {
        return Err(ReadError::Conflict);
    }
    let next = current.checked_add(1).ok_or(INVALID)?;
    sqlx::query(
        "update private.messaging_write_settings set title=$2,description=$3,settings_version=$4
        where id=$1::text::uuid and settings_version=$5 returning id",
    )
    .bind(&room)
    .bind(title)
    .bind(p.p_description.trim_matches(' '))
    .bind(next)
    .bind(current)
    .fetch_optional(&mut *db)
    .await?
    .ok_or(ReadError::Conflict)?;
    sqlx::query(crate::admin_activity::MESSAGING_WRITE_SETTINGS_LOG)
        .bind(room)
        .bind(json!({"version":next}).to_string())
        .execute(db)
        .await?;
    Ok(json!(next))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Retention {
    #[serde(deserialize_with = "Option::deserialize")]
    p_room_id: Option<String>,
    #[serde(deserialize_with = "Option::deserialize")]
    p_hours: Option<i32>,
    p_expected_version: i32,
}

// General chat is internal only. The default can be changed only by a
// deletion administrator, even when the caller can moderate individual rooms.
pub(super) async fn retention(db: &mut PgConnection, p: Retention) -> Result<Value> {
    let room = p.p_room_id.as_deref().map(id).transpose()?;
    let input = Policy {
        p_room_id: room.clone(),
    };
    if policy(
        db,
        Policy {
            p_room_id: room.clone(),
        },
    )
    .await?["can_edit"]
        != true
    {
        return Err(DENIED);
    }
    let version = p.p_expected_version;
    if version < 0
        || (room.is_none() && p.p_hours.is_none())
        || p.p_hours
            .is_some_and(|hours| !crate::chat_retention::PERIODS.contains(&hours))
    {
        return Err(BAD);
    }
    let next = version.checked_add(1).ok_or(BAD)?;
    sqlx::query("select pg_advisory_xact_lock(hashtextextended('chat-retention',0))")
        .execute(&mut *db)
        .await?;
    let result = if let Some(key) = &room {
        sqlx::query(
            "select id from private.messaging_write_retention where id=$1::text::uuid for update",
        )
        .bind(key)
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
        sqlx::query(
            "update private.messaging_write_retention set retention_hours=$1,retention_version=$2
            where id=$3::text::uuid and retention_version=$4",
        )
        .bind(p.p_hours)
        .bind(next)
        .bind(key)
        .bind(version)
        .execute(&mut *db)
        .await?
    } else {
        sqlx::query(
            "update private.messaging_write_default set hours=$1,version=$2 where version=$3",
        )
        .bind(p.p_hours)
        .bind(next)
        .bind(version)
        .execute(&mut *db)
        .await?
    };
    if result.rows_affected() != 1 {
        return Err(ReadError::Conflict);
    }
    sqlx::query(crate::admin_activity::MESSAGING_WRITE_RETENTION_LOG)
        .bind(&room)
        .bind(json!({"hours":p.p_hours}).to_string())
        .execute(&mut *db)
        .await?;
    policy(db, input).await
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Reaction {
    p_message_id: String,
    p_emoji: String,
    #[serde(default)]
    p_remove: bool,
}

pub(super) async fn react(db: &mut PgConnection, p: Reaction) -> Result<Value> {
    let message = id(&p.p_message_id)?;
    sqlx::query("select room_id from private.messaging_message_keys where id=$1::text::uuid and deleted_at is null")
        .bind(&message).fetch_optional(&mut *db).await?.ok_or(DENIED)?;
    if !matches!(p.p_emoji.as_str(), "👍" | "❤️" | "🎉" | "💡" | "👀" | "✅") {
        return Err(BAD);
    }
    let removed: Option<String> = if p.p_remove {
        Some(
            sqlx::query_scalar("select clock_timestamp()::text")
                .fetch_one(&mut *db)
                .await?,
        )
    } else {
        None
    };
    let updated = sqlx::query(
        "update private.messaging_write_reaction set removed_at=$3::text::timestamptz
        where message_id=$1::text::uuid and emoji=$2",
    )
    .bind(&message)
    .bind(&p.p_emoji)
    .bind(&removed)
    .execute(&mut *db)
    .await?;
    if updated.rows_affected() == 0 {
        sqlx::query(
            "insert into private.messaging_write_reaction(message_id,user_id,emoji,removed_at)
            values($1::text::uuid,auth.uid(),$2,$3::text::timestamptz)",
        )
        .bind(message)
        .bind(p.p_emoji)
        .bind(removed)
        .execute(db)
        .await?;
    }
    Ok(Value::Null)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Hide {
    p_message_id: String,
}

/// Retain the observed generation across the hide and membership update.
/// Replaying an already hidden message must not invalidate the cursor twice.
struct Generation(i64);
impl Generation {
    async fn lock(db: &mut PgConnection, room: &str) -> Result<Self> {
        let version=sqlx::query_scalar("select hidden_generation from private.messaging_write_generation where room_id=$1::text::uuid for update")
            .bind(room).fetch_optional(&mut *db).await?.ok_or(DENIED)?;
        kind(db, room).await?;
        Ok(Self(version))
    }
    async fn commit(self, db: &mut PgConnection, room: &str, clear: bool) -> Result<Value> {
        let next = self.0.checked_add(1).ok_or(INVALID)?;
        let query = if clear {
            "update private.messaging_write_clear set personal_history_cleared=true,
             personal_archived=false,pinned=false,pinned_rank=null,manual_unread_at=null,
             hidden_generation=$3 where room_id=$1::text::uuid and hidden_generation=$2"
        } else {
            "update private.messaging_write_generation set hidden_generation=$3
             where room_id=$1::text::uuid and hidden_generation=$2"
        };
        if sqlx::query(query)
            .bind(room)
            .bind(self.0)
            .bind(next)
            .execute(db)
            .await?
            .rows_affected()
            != 1
        {
            return Err(DENIED);
        }
        Ok(Value::Null)
    }
}

pub(super) async fn hide(db: &mut PgConnection, p: Hide) -> Result<Value> {
    let message = id(&p.p_message_id)?;
    let room: String = sqlx::query_scalar(
        "select room_id::text from private.messaging_message_keys where id=$1::text::uuid",
    )
    .bind(&message)
    .fetch_optional(&mut *db)
    .await?
    .ok_or(DENIED)?;
    let generation = Generation::lock(db, &room).await?;
    if !ArchiveHide::Message(&message).apply(db).await? {
        return Ok(Value::Null);
    }
    generation.commit(db, &room, false).await
}

pub(super) async fn clear(db: &mut PgConnection, p: Room) -> Result<Value> {
    let room = id(&p.p_room_id)?;
    pins::lock(db).await?;
    let generation = Generation::lock(db, &room).await?;
    ArchiveHide::Room(&room).apply(db).await?;
    generation.commit(db, &room, true).await
}
