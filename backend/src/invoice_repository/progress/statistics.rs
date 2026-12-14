use super::*;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Page {
    p_run_id: String,
    p_after_user_id: Option<String>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Filter {
    p_run_id: String,
    p_after_user_id: Option<String>,
    p_attendance_filter: String,
}
pub(super) async fn read(db: &mut PgConnection, input: Page) -> Result<Value> {
    filtered(
        db,
        Filter {
            p_run_id: input.p_run_id,
            p_after_user_id: input.p_after_user_id,
            p_attendance_filter: "all".into(),
        },
    )
    .await
}
pub(super) async fn filtered(db: &mut PgConnection, input: Filter) -> Result<Value> {
    let run = id(&input.p_run_id)?;
    let after = input.p_after_user_id.as_deref().map(id).transpose()?;
    let premium = context(db, &run, None)
        .await?
        .try_get::<bool, _>("premium")?;
    let filter = input.p_attendance_filter.as_str();
    if !matches!(filter, "all" | "absent" | "unmarked" | "excused") {
        return Err(BAD);
    }
    // Pin the instant across reads. A session ending exactly at that instant
    // counts towards attendance but ratings remain hidden until strictly later.
    let (observed, elapsed, completed): (String, i64, bool) = sqlx::query_as(
        "select statement_timestamp()::text,count(*) filter(where ends_at<=statement_timestamp()),
 coalesce(max(ends_at)<statement_timestamp(),false) from private.progress_sessions",
    )
    .fetch_one(&mut *db)
    .await?;
    let lecturers = if premium {
        array(sqlx::query_scalar("select row_to_json(item)::text from
 (select t.id,t.display_name name,count(e.score) as count,avg(e.score) as average
 from (select distinct run_id,id,display_name from private.evaluation_lecturers) t left join private.progress_scores e on $2 and e.subject_id=t.id
 where t.run_id=$1::text::uuid group by t.id,t.display_name) item order by item.name,item.id")
 .bind(&run).bind(completed).fetch_all(&mut *db).await?)?
    } else {
        json!([])
    };
    let rows=sqlx::query("select p.user_id::text,p.name,
 count(*) filter(where a.register_status='present' or (a.register_status is null and a.state='attended')) as present,
 count(*) filter(where a.register_status='absent' or (a.register_status is null and a.state='absent')) as absent,
 count(*) filter(where a.register_status='excused') as excused
 from private.progress_members p left join private.progress_marks a on a.user_id=p.user_id and a.ends_at<=$1::text::timestamptz
 group by p.user_id,p.name order by p.user_id").bind(observed).fetch_all(db).await?;
    let count = rows.len();
    let (mut present, mut absent, mut excused) = (0_i64, 0_i64, 0_i64);
    let mut participants = vec![];
    for row in rows {
        let key = text(&row, "user_id")?;
        let p: i64 = row.try_get("present")?;
        let a: i64 = row.try_get("absent")?;
        let e: i64 = row.try_get("excused")?;
        present += p;
        absent += a;
        excused += e;
        if participants.len() > 50 || after.as_deref().is_some_and(|k| k >= key) {
            continue;
        }
        let include = match filter {
            "absent" => a > 0,
            "excused" => e > 0,
            "unmarked" => p + a + e < elapsed,
            _ => true,
        };
        if include {
            participants.push(
                json!({"user_id":key,"name":text(&row,"name")?,"present":p,"absent":a,"excused":e}),
            );
        }
    }
    let more = participants.len() > 50;
    participants.truncate(50);
    let next = participants.last().filter(|_| more).map(|p| &p["user_id"]);
    Ok(
        json!({"totals":{"elapsed_sessions":elapsed,"participants":count,"present":present,"absent":absent,"excused":excused},
 "premium":premium,"completed":completed,"lecturers":lecturers,"participants":participants,"next_after":next}),
    )
}
