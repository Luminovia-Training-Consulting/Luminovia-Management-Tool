use super::*;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Read {
    p_run_id: String,
    p_round_number: Option<i32>,
}
fn attachment(r: &PgRow) -> Result<Value> {
    let name = match optional(r, "mime_type")? {
        Some("application/pdf") => "peer-attachment.pdf",
        Some("text/plain") => "peer-attachment.txt",
        _ => return Ok(Value::Null),
    };
    Ok(json!({"version_id":text(r,"attachment_version")?,"name":name}))
}
fn entry(r: &PgRow) -> Result<Value> {
    Ok(
        json!({"body":text(r,"body")?,"revision":n(r,"revision")?,"approved":flag(r,"approved")?,"attachment":attachment(r)?}),
    )
}
fn feedback(r: &PgRow) -> Result<Value> {
    Ok(
        json!({"feedback":optional(r,"feedback")?,"scores":data(r,"scores")?,"dispute":optional(r,"dispute")?,"resolution":optional(r,"resolution")?}),
    )
}
pub(super) async fn read(db: &mut PgConnection, p: Read) -> Result<Value> {
    let s = Scope::load(db, &p.p_run_id, false).await?;
    if !(s.staff || s.learner) {
        return Err(DENIED);
    }
    let rows=bounded(sqlx::query("select round_number,prompt,stage from private.coursework_rounds order by round_number desc limit $1")
        .bind(LIMIT).fetch_all(&mut *db).await?)?;
    let mut rounds = Vec::new();
    for r in rows {
        rounds.push(json!({"number":n(&r,"round_number")?,"prompt":text(&r,"prompt")?,"stage":text(&r,"stage")?}));
    }
    let mut available = Vec::new();
    if s.staff && s.writable {
        let assignments=sqlx::query("select d.id::text,d.title,d.version from private.coursework_definitions d where version=published_version order by d.title,d.id limit 100")
            .fetch_all(&mut *db).await?;
        for r in assignments {
            available.push(
                json!({"id":text(&r,"id")?,"title":text(&r,"title")?,"version":n(&r,"version")?}),
            );
        }
    }
    let mut result = json!({"round_number":null,"rounds":rounds,"assignment_rubric":null,"scoring_rubric":null,"available_assignments":available,
        "prompt":null,"stage":null,"can_write":s.writable,"can_moderate":s.staff&&s.writable,"entries":[],"reviews":[],
        "assignment":null,"received":null,"own_entry":null});
    let selected = match p.p_round_number {
        Some(n) => Some(n),
        None => {
            super::super::ordered_rows::number(
                db,
                sqlx::query("select round_number::int from private.coursework_rounds"),
            )
            .await?
        }
    };
    let round=sqlx::query("select round_number,prompt,stage,assignment_rubric::text,scoring_rubric::text from private.coursework_rounds where round_number=$1")
        .bind(selected).fetch_optional(&mut *db).await?;
    let Some(r) = round else {
        return if p.p_round_number.is_some() {
            Err(BAD)
        } else {
            Ok(result)
        };
    };
    let number = n(&r, "round_number")?;
    setting(db, "round", &number.to_string()).await?;
    let stage = text(&r, "stage")?;
    result["round_number"] = json!(number);
    result["prompt"] = json!(text(&r, "prompt")?);
    result["stage"] = json!(stage);
    result["assignment_rubric"] = data(&r, "assignment_rubric")?;
    result["scoring_rubric"] = data(&r, "scoring_rubric")?;
    if s.staff {
        let mut items = Vec::new();
        if stage == "collecting" {
            let entries=sqlx::query("select id::text,body,revision,approved,attachment_version::text,mime_type from private.coursework_entries order by id limit 60")
                .fetch_all(db).await?;
            for e in entries {
                let mut value = entry(&e)?;
                value["id"] = json!(text(&e, "id")?);
                items.push(value);
            }
            result["entries"] = Value::Array(items);
        } else {
            let reviews=sqlx::query("select id::text,approved,feedback,scores::text,dispute,resolution from private.coursework_moderation order by id limit 60")
                .fetch_all(db).await?;
            for e in reviews {
                let mut value = feedback(&e)?;
                value["id"] = json!(text(&e, "id")?);
                value["approved"] = json!(flag(&e, "approved")?);
                items.push(value);
            }
            result["reviews"] = Value::Array(items);
        }
    } else {
        if let Some(e)=sqlx::query("select body,revision,approved,attachment_version::text,mime_type from private.coursework_entries").fetch_optional(&mut *db).await?{
            result["own_entry"]=entry(&e)?;
        }
        if let Some(e)=sqlx::query("select body,feedback,scores::text,attachment_version::text,mime_type from private.coursework_outgoing").fetch_optional(&mut *db).await?{
            result["assignment"]=json!({"body":text(&e,"body")?,"feedback":optional(&e,"feedback")?,"scores":data(&e,"scores")?,"attachment":attachment(&e)?});
        }
        if let Some(e) = sqlx::query(
            "select feedback,scores::text,dispute,resolution from private.coursework_incoming",
        )
        .fetch_optional(db)
        .await?
        {
            result["received"] = feedback(&e)?;
        }
    }
    Ok(result)
}
