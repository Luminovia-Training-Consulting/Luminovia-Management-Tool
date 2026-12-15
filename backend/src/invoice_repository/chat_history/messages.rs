use super::*;
use std::collections::BTreeMap;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Page {
    p_room_id: String,
    p_before_at: Option<String>,
    p_before_id: Option<String>,
    p_search: Option<String>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct List {
    p_room_id: String,
    p_before_at: Option<String>,
    p_before_id: Option<String>,
    p_search: Option<String>,
    #[serde(default = "default_limit")]
    p_limit: i64,
}
fn default_limit() -> i64 {
    50
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Context {
    p_room_id: String,
    p_message_id: String,
}
#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Plain,
    Mentions,
    History,
    Context,
}
impl List {
    fn page(self) -> Page {
        Page {
            p_room_id: self.p_room_id,
            p_before_at: self.p_before_at,
            p_before_id: self.p_before_id,
            p_search: self.p_search,
        }
    }
}
pub(super) async fn plain(db: &mut PgConnection, p: List) -> Result<Value> {
    let limit = p.p_limit;
    read(db, p.page(), limit, Mode::Plain).await
}
pub(super) async fn mentions(db: &mut PgConnection, p: List) -> Result<Value> {
    let limit = p.p_limit;
    read(db, p.page(), limit, Mode::Mentions).await
}
pub(super) async fn page(db: &mut PgConnection, p: Page) -> Result<Value> {
    read(db, p, 40, Mode::History).await
}
pub(super) async fn context(db: &mut PgConnection, p: Context) -> Result<Value> {
    read(
        db,
        Page {
            p_room_id: p.p_room_id,
            p_before_id: Some(p.p_message_id),
            p_before_at: None,
            p_search: None,
        },
        8,
        Mode::Context,
    )
    .await
}
async fn read(db: &mut PgConnection, mut p: Page, limit: i64, mode: Mode) -> Result<Value> {
    let room = scope(db, &p.p_room_id).await?;
    let term = p.p_search.unwrap_or_default();
    if term.chars().count() > 200 || term.contains('\0') {
        return Err(BAD);
    }
    if mode == Mode::Context {
        // An inclusive visible anchor yields the same page as an exclusive
        // cursor at the next physical row, without reading a hidden message.
        let anchor = id(p.p_before_id.as_deref().ok_or(BAD)?)?;
        let Some(at)=sqlx::query_scalar::<_,String>("select created_at::text from private.history_messages where id=$1::text::uuid and deleted_at is null").bind(&anchor).fetch_optional(&mut *db).await? else{return Ok(Value::Null)};
        p.p_before_at = Some(super::super::records::instant(&at)?);
    }
    let mut cursor = Cursor::new(p.p_before_at, p.p_before_id, limit, 100)?;
    let mut rows = scan(db, &mut cursor, mode == Mode::Context, &term.to_lowercase()).await?;
    decorate(db, &mut rows, mode, room.moderate).await?;
    Ok(Value::Array(rows))
}
async fn scan(
    db: &mut PgConnection,
    cursor: &mut Cursor,
    mut inclusive: bool,
    search: &str,
) -> Result<Vec<Value>> {
    let mut result = Vec::new();
    let limit = usize::try_from(cursor.limit).map_err(|_| BAD)?;
    let batch = if search.is_empty() { cursor.limit } else { 100 };
    // Bound each database fetch and decryption call. A search may span
    // multiple batches before enough matches have been found.
    loop {
        // Select a fixed seek predicate in Rust, keeping the tuple index
        // usable for later pages even after PostgreSQL caches a generic plan.
        macro_rules! page {
            ($predicate:literal) => {sqlx::query(concat!(
                "select id::text, room_id::text, sender_id::text, sender_name, ciphertext,
                 document_id::text, created_at::text, edited_at::text, deleted_at::text, content_version
                 from private.history_messages m where (not $1 or deleted_at is null) ",
                 $predicate," order by m.created_at desc,m.id desc limit $2"
            )).bind(!search.is_empty()).bind(batch)};
        }
        let query = match (cursor.at.as_deref(), cursor.key.as_deref()) {
            (None, None) => page!(""),
            (Some(at), Some(key)) => {
                let q = if inclusive {
                    page!("and (created_at,id)<=($3::text::timestamptz,$4::text::uuid)")
                } else {
                    page!("and (created_at,id)<($3::text::timestamptz,$4::text::uuid)")
                };
                q.bind(at).bind(key)
            }
            _ => return Err(BAD),
        };
        let rows = query.fetch_all(&mut *db).await?;
        let rows = projection::reveal(rows, projection::message).await?;
        let Some(last) = rows.last() else { break };
        cursor.at = Some(text(&last["created_at"])?.into());
        cursor.key = Some(text(&last["id"])?.into());
        inclusive = false;
        let end = rows.len() < batch as usize;
        for mut row in rows {
            if row["deleted_at"].is_null() {
                let body = text(&row["body"])?;
                if !search.is_empty() && !body.to_lowercase().contains(search) {
                    continue;
                }
            } else {
                row["body"] = json!("")
            }
            result.push(row);
            if result.len() == limit {
                return Ok(result);
            }
        }
        if end {
            break;
        }
    }
    Ok(result)
}
async fn decorate(
    db: &mut PgConnection,
    rows: &mut [Value],
    mode: Mode,
    moderate: bool,
) -> Result<()> {
    if rows.is_empty() {
        return Ok(());
    }
    let keys = rows
        .iter()
        .map(|r| text(&r["id"]).map(str::to_owned))
        .collect::<Result<Vec<_>>>()?;
    let mut reactions = reactions(db, &keys).await?;
    let mut mentions = BTreeMap::<String, Vec<Value>>::new();
    if mode != Mode::Plain {
        for r in sqlx::query("select id::text,user_id::text,display_name from private.history_mentions where id=any($1::text[]::uuid[]) order by display_name,user_id").bind(&keys).fetch_all(&mut *db).await?{
mentions.entry(r.try_get("id")?).or_default().push(json!({"user_id":r.try_get::<String,_>("user_id")?,"display_name":r.try_get::<String,_>("display_name")?}));
}
    }
    let parents = if matches!(mode, Mode::History | Mode::Context) {
        replies::parents(db, &keys).await?
    } else {
        Value::Null
    };
    for (row, key) in rows.iter_mut().zip(keys) {
        let mut out = fields(
            row,
            "id room_id sender_id sender_name body document_id created_at edited_at deleted_at",
        );
        out["reactions"] = Value::Array(reactions.remove(&key).unwrap_or_default());
        if mode != Mode::Plain {
            out["content_version"] = row["content_version"].clone();
            out["mentions"] = Value::Array(mentions.remove(&key).unwrap_or_default());
            out["can_moderate"] = json!(moderate);
        }
        if let Some(parent) = parents.get(&key) {
            out["reply"] = parent.clone();
        }
        *row = out;
    }
    Ok(())
}

// Keep the database's emoji collation, consuming one group at a time.
// The projection never supplies another person's reaction identity.
async fn reactions(db: &mut PgConnection, keys: &[String]) -> Result<BTreeMap<String, Vec<Value>>> {
    let mut result = BTreeMap::<String, Vec<Value>>::new();
    let mut stream=sqlx::query_as::<_,(String,String,bool)>(
 "select id::text,emoji,mine from private.history_reaction_facts where id=any($1::text[]::uuid[]) order by id,emoji")
 .bind(keys).fetch(db);
    let mut current: Option<(String, String, i64, bool)> = None;
    let mut emit = |(key, emoji, count, mine): (String, String, i64, bool)| {
        result
            .entry(key)
            .or_default()
            .push(json!({"emoji":emoji,"count":count,"mine":mine}));
    };
    while let Some(row) = std::future::poll_fn(|cx| stream.as_mut().poll_next(cx)).await {
        let (key, emoji, own) = row?;
        if let Some((id, symbol, count, mine)) = &mut current
            && *id == key
            && *symbol == emoji
        {
            *count += 1;
            *mine |= own;
        } else if let Some(previous) = current.replace((key, emoji, 1, own)) {
            emit(previous);
        }
    }
    if let Some(last) = current {
        emit(last)
    }
    Ok(result)
}
