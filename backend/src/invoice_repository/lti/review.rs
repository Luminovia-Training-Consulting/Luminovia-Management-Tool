use super::*;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Request {
    p_id: String,
    p_action: String,
}

fn validate(v: &Value) -> Result<()> {
    for (k, x) in v.as_object().ok_or(BAD)? {
        match k.as_str() {
            "gradesReleased" if x.is_boolean() => {}
            "scoreMaximum" => {}
            "label" | "resourceId" | "tag" => {
                let s = x.as_str().ok_or(BAD)?;
                let cap = if k == "label" { 300 } else { 500 };
                if s.trim_matches(' ').is_empty()
                    || s.chars().count() > cap
                    || s.chars().any(char::is_control)
                {
                    return Err(BAD);
                }
            }
            _ => return Err(BAD),
        }
    }
    if !(0.000001..=1e12).contains(&v["scoreMaximum"].as_f64().ok_or(BAD)?) {
        return Err(BAD);
    }
    Ok(())
}
pub(super) async fn review(db: &mut PgConnection, p: Request) -> Result<Value> {
    let link = id(&p.p_id)?;
    let action = p.p_action.as_str();
    if !matches!(action, "read" | "publish" | "withdraw") {
        return Err(BAD);
    }
    let run = writer(db, None, &link, action).await?;
    if action == "withdraw" {
        if sqlx::query("update private.placement_withdraw set active=false where active")
            .execute(&mut *db)
            .await?
            .rows_affected()
            == 1
        {
            audit(
                db,
                &run,
                "course.lti_resource_withdrawn",
                json!({"link":link}),
            )
            .await?;
        }
        return Ok(json!({"run_id":run}));
    }
    sqlx::query("select id from private.placement_pin for share")
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    let stage = sqlx::query(
        "select registration_id::text,selection::text,ags_enabled from private.placement_stage",
    )
    .fetch_optional(&mut *db)
    .await?
    .ok_or(DENIED)?;
    let registration = text(&stage, "registration_id")?;
    let selection = parse(
        stage
            .try_get::<Option<&str>, _>("selection")?
            .unwrap_or("null"),
    )?;
    let line = selection.get("lineItem");
    let title = selection["title"].as_str();
    let label = line.and_then(|l| l["label"].as_str()).or(title);
    if action == "publish" {
        let name = title.ok_or(BAD)?.trim_matches(' ');
        let url = selection["url"].as_str().ok_or(BAD)?;
        if line.is_some() && !flag(&stage, "ags_enabled")? {
            return Err(DENIED);
        }
        let custom = selection
            .get("custom")
            .cloned()
            .unwrap_or_else(|| json!({}));
        let added=sqlx::query("insert into private.placement_publish(id,registration_id,title,target_uri,custom) values($1::text::uuid,$2::text::uuid,$3,$4,$5::text::jsonb) on conflict do nothing")
 .bind(&link).bind(registration).bind(name).bind(url).bind(custom.to_string()).execute(&mut *db).await?.rows_affected()==1;
        if added {
            if let Some(item) = line {
                validate(item)?;
                sqlx::query("insert into private.placement_line(registration_id,id,resource_link_id,label,score_maximum,resource_id,tag) values($1::text::uuid,$2::text::uuid,$2::text::uuid,$3,$4::text::numeric,$5,$6)")
 .bind(registration).bind(&link).bind(label.ok_or(BAD)?.trim_matches(' ')).bind(item["scoreMaximum"].to_string()).bind(item["resourceId"].as_str()).bind(item["tag"].as_str()).execute(&mut *db).await?;
            }
            audit(
                db,
                &run,
                "course.lti_resource_published",
                json!({"link":link,"line_item":line.map(|_|&link)}),
            )
            .await?;
        }
    }
    let published: bool =
        sqlx::query_scalar("select exists(select from private.placement_resource where active)")
            .fetch_one(db)
            .await?;
    let mut result =
        json!({"run_id":run,"title":title,"target_uri":selection["url"],"published":published});
    if let Some(item) = line {
        result["line_item"] = json!({"label":label,"maximum":item["scoreMaximum"]});
    }
    Ok(result)
}
