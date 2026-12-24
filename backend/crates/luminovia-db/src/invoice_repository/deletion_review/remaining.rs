//! Review-only roots. Physical removal has its own, narrower registry.
use super::*;
use authority::Actor;
use key_filter::Key;
pub(super) fn root(kind: &str) -> Option<&'static str> {
    roots_dao::additional(kind)
}

pub(super) fn scope(c: &Catalog, kind: &str, id: &str) -> Result<Scope> {
    let id = uuid(id)?;
    let mut s = Scope::base(c, kind, &id)?;
    match kind {
        "assignment" => {
            s.add("private.assignment_removal_appeals", Key::Claim.one(&id));
            use selector_dao::appeal::Link;
            s.add("public.notifications", Link::ClaimNotice.fingerprint(&id));
            let outbox = Link::ClaimOutbox.fingerprint(&id);
            for table in [
                "private.notification_email_outbox",
                "private.notification_push_outbox",
            ] {
                s.add(table, &outbox);
            }
            s.receipts();
        }
        "wiki_page" => {
            for table in [
                "private.wiki_revision_attachments",
                "private.wiki_revision_course_templates",
            ] {
                s.add(table, Key::Page.one(&id));
            }
        }
        "message" => {
            for table in [
                "public.message_reactions",
                "public.chat_message_revisions",
                "private.chat_hidden_messages",
                "private.chat_topic_message_pins",
            ] {
                s.add(table, Key::Message.one(&id));
            }
            s.add(
                "private.chat_message_replies",
                selector_dao::chat::direct_reply(&id),
            );
            s.add("private.chat_reply_requests", Key::Reply.one(&id));
        }
        _ => {}
    }
    Ok(s)
}

async fn target(db: &mut PgConnection, kind: &str, id: &str) -> Result<()> {
    local_context!(db,
        "review_kind" => kind,
        "review_id" => uuid(id)?,
    )
    .await?;
    Ok(())
}

pub(super) async fn authorize(
    db: &mut PgConnection,
    a: &mut Actor,
    kind: &str,
    id: &str,
) -> Result<bool> {
    target(db, kind, id).await?;
    a.mode = match kind {
        "saved_job_view" => "owner",
        "chat_room" | "message" | "invoice" | "payment" | "contract" => "scoped",
        _ if a.admin => "admin",
        _ => return Ok(false),
    };
    if a.mode == "scoped" {
        let Some(context) = scoped(db, a, kind, id).await? else {
            return Ok(false);
        };
        a.review_context = context;
        return Ok(true);
    }
    if kind == "building_block" {
        a.label = crate::invoice_repository::projection_dao::deletion_block_label()
            .scalar_optional(db)
            .await?;
        return Ok(a.label.is_some());
    }
    roots_dao::visible(db, kind, id).await
}

async fn scoped(db: &mut PgConnection, a: &Actor, kind: &str, id: &str) -> Result<Option<Value>> {
    match kind {
        "contract" if a.has("contracts.manage") => {
            let Some(own) = roots_dao::contract_owner(db, id).await? else {
                return Ok(None);
            };
            Ok((own || a.has("contracts.read"))
                .then(|| json!({"permission":"contracts.manage","read_contracts":!own})))
        }
        "invoice" | "payment" if a.has("finance.manage") => {
            Ok(roots_dao::finance_visible(db, kind, id)
                .await?
                .then(|| json!({"permission":"finance.manage"})))
        }
        "chat_room" | "message" => {
            let Some((room, room_kind, owner, author)) = room_access(db).await? else {
                return Ok(None);
            };
            if kind == "chat_room" {
                let admin_topic = !owner && room_kind == "topic" && a.admin;
                if !owner
                    && !admin_topic
                    && !(matches!(room_kind.as_str(), "participant_course" | "lecturer_course")
                        && a.has("courses.manage"))
                {
                    return Ok(None);
                }
                let permission = (!owner && !admin_topic).then_some("courses.manage");
                let mut ctx = json!({"room_id":room,"room_kind":room_kind,"requires_owner":owner,"permission":permission});
                if admin_topic {
                    ctx["requires_admin"] = json!(true);
                }
                Ok(Some(ctx))
            } else {
                if !author && (room_kind == "dm" || !(owner || a.has("chat.moderate"))) {
                    return Ok(None);
                }
                Ok(Some(
                    json!({"room_id":room,"room_kind":room_kind,"is_author":author,"permission":(!author&&!owner).then_some("chat.moderate")}),
                ))
            }
        }
        _ => Ok(None),
    }
}
async fn room_access(db: &mut PgConnection) -> Result<Option<(String, String, bool, bool)>> {
    Ok(
        crate::invoice_repository::projection_dao::deletion_visible_room()
            .record_optional(db)
            .await?,
    )
}

pub(super) async fn replay(
    db: &mut PgConnection,
    a: &Actor,
    row: &sqlx::postgres::PgRow,
) -> Result<()> {
    let kind = row.try_get::<&str, _>("kind")?;
    let id = row.try_get::<&str, _>("target_id")?;
    let mode = row.try_get::<&str, _>("authority")?;
    let raw = row.try_get::<&str, _>("authorization_context")?;
    let ctx: Value = serde_json::from_str(raw).map_err(|_| DENIED)?;
    if !row.try_get::<bool, _>("applied")? {
        let current = authority::authorize(db, kind, id).await?.ok_or(DENIED)?;
        if mode != current.mode || current.review_context != ctx {
            return Err(DENIED);
        }
        return Ok(());
    }
    let valid = match kind {
        "saved_job_view" => mode == "owner",
        "invoice" | "payment" => mode == "scoped" && a.has("finance.manage"),
        "contract" => {
            mode == "scoped"
                && a.has("contracts.manage")
                && (ctx["read_contracts"] == false || a.has("contracts.read"))
        }
        "message" | "chat_room" => {
            if mode != "scoped" || ctx["permission"].as_str().is_some_and(|p| !a.has(p)) {
                return Err(DENIED);
            }
            // A removed room no longer has members. A removed message still
            // requires visibility of its original room and any moderation role.
            if kind == "chat_room" {
                if ctx["requires_admin"] == true && !a.admin {
                    return Err(DENIED);
                }
                let include_management = match ctx["room_kind"].as_str() {
                    Some("general") => false,
                    Some("topic" | "lecturer_course") => true,
                    Some(_) => return Ok(()),
                    None => return Err(DENIED),
                };
                roots_dao::can_replay_room(db, include_management).await?
            } else {
                target(db, "chat_room", ctx["room_id"].as_str().ok_or(DENIED)?).await?;
                let (_, k, owner, _) = room_access(db).await?.ok_or(DENIED)?;
                ctx["room_kind"] == k
                    && (ctx["is_author"] == true
                        || (k != "dm" && (owner || a.has("chat.moderate"))))
            }
        }
        _ => mode == "admin" && a.admin,
    };
    if valid { Ok(()) } else { Err(DENIED) }
}

// Only key columns used by the declared graph and a canonical row digest
// are available. Keep stored predicates independent of installer view names.
const KEYS: &[(&str, &str)] = &[
    ("public.wiki_pages", "private.deletion_keys_wiki_pages"),
    (
        "public.wiki_revisions",
        "private.deletion_keys_wiki_revisions",
    ),
    (
        "public.forum_threads",
        "private.deletion_keys_forum_threads",
    ),
    ("public.forum_posts", "private.deletion_keys_forum_posts"),
    (
        "public.forum_subscriptions",
        "private.deletion_keys_forum_subscriptions",
    ),
    (
        "public.forum_reports",
        "private.deletion_keys_forum_reports",
    ),
    (
        "public.forum_post_revisions",
        "private.deletion_keys_forum_post_revisions",
    ),
    (
        "private.saved_job_views",
        "private.deletion_keys_saved_job_views",
    ),
];
pub(super) fn projection(table: &str) -> Option<&'static str> {
    KEYS.iter()
        .find_map(|&(t, view)| (table == t).then_some(view))
}

pub(super) fn query(sql: String) -> String {
    KEYS.iter().fold(sql, |q, (t, view)| {
        q.replace(&format!("from {t} "), &format!("from {view} "))
    })
}
