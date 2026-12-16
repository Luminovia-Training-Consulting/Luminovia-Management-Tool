use super::{DENIED, Result, target, uuid};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::PgConnection;
mod dao;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct CourseRoom {
    p_run_id: Option<String>,
}

pub(super) async fn open(db: &mut PgConnection, input: CourseRoom) -> Result<Value> {
    let course = uuid(input.p_run_id.as_deref().ok_or(DENIED)?)?;
    target(db, "luminovia.academy_course", &course).await?;
    let (edition, premium, title) = dao::scope(db).await?.ok_or(DENIED)?;
    // Check before looking up the room. Creating the first room and reopening
    // an existing one require the same entitlement.
    if premium != Some(true) {
        return Err(DENIED);
    }
    if edition == "internal" {
        dao::lock(db, dao::Gate::Run).await?;
        dao::lock(db, dao::Gate::Platform).await?;
        dao::lock(db, dao::Gate::Organisation).await?;
        dao::lock(db, dao::Gate::Premium).await?;
    } else {
        dao::lock(db, dao::Gate::Installation).await?;
    }
    let actor = dao::actor(db).await?.ok_or(DENIED)?;
    dao::lock(db, dao::Gate::Run).await?;
    dao::lock(db, dao::Gate::Organisation).await?;
    dao::advisory(db, &course).await?;
    if let Some(room) = dao::lock_room(db).await? {
        return dao::member(db).await?.then_some(json!(room)).ok_or(DENIED);
    }
    let room = dao::create_room(db, &course, title.chars().take(120).collect()).await?;
    seed_room(db, &room, &actor).await?;
    dao::audit(db, &room, json!({"run_id":course}).to_string()).await?;
    Ok(json!(room))
}

// This serializable writer keeps one snapshot across pages. User IDs are
// distinct in the actor-scoped seed view. Preserve both creator origins.
async fn seed_room(db: &mut PgConnection, room: &str, actor: &str) -> Result<()> {
    let mut after = None;
    let mut creator_enrolled = false;
    loop {
        let batch = dao::seed_batch(db, after.as_deref()).await?;
        if !batch.is_empty() {
            creator_enrolled |= batch.iter().any(|id| id == actor);
            dao::add_members(db, room, actor, &batch, true).await?;
        }
        if batch.len() < dao::SEED_BATCH {
            break;
        }
        after = batch.into_iter().last();
    }
    if !creator_enrolled {
        dao::add_members(db, room, actor, &[actor.to_owned()], false).await?;
    }
    Ok(())
}
