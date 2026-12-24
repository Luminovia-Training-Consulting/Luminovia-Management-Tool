//! Static, allowlisted columns for each workspace response. Each field has
//! one SQL transport type and one wire decoder. Extra columns added to a
//! protected view cannot silently appear in the browser's response.
use super::{INVALID, Result, Value, json};
use crate::invoice_repository::builder::{statement, text, uuid};
use crate::invoice_repository::records::instant;
use sea_query::{
    Expr, ExprTrait, Func, JoinType, NullOrdering, Order, PostgresQueryBuilder, Query,
    SelectStatement,
};
use sqlx::{PgConnection, Row, postgres::PgRow};

#[derive(Clone, Copy)]
enum Kind {
    Text,
    Flag,
    Integer,
    Time,
    Document,
}
pub(super) struct Shape {
    source: &'static str,
    order: &'static [(&'static str, Order)],
    academy: bool,
    fields: &'static [(&'static str, Kind)],
}
impl Shape {
    pub(super) fn build(&self, row: &PgRow) -> Result<Value> {
        let mut output = serde_json::Map::with_capacity(self.fields.len());
        for &(key, kind) in self.fields {
            let value = match kind {
                Kind::Text => json!(row.try_get::<Option<&str>, _>(key)?),
                Kind::Flag => json!(row.try_get::<Option<bool>, _>(key)?),
                Kind::Integer => json!(row.try_get::<Option<i64>, _>(key)?),
                Kind::Time => json!(
                    row.try_get::<Option<&str>, _>(key)?
                        .map(instant)
                        .transpose()?
                ),
                Kind::Document => match row.try_get::<Option<&str>, _>(key)? {
                    Some(s) => serde_json::from_str(s).map_err(|_| INVALID)?,
                    None => Value::Null,
                },
            };
            output.insert(key.into(), value);
        }
        Ok(Value::Object(output))
    }
    pub(super) async fn rows(&self, db: &mut PgConnection) -> Result<Vec<Value>> {
        let (sql, args) = statement(&self.select());
        let mut stream = sqlx::query_with(sql, args).fetch(db);
        let mut items = Vec::new();
        while let Some(row) = std::future::poll_fn(|cx| stream.as_mut().poll_next(cx)).await {
            items.push(self.build(&row?)?);
        }
        Ok(items)
    }
    pub(super) async fn one(&self, db: &mut PgConnection) -> Result<Value> {
        let (sql, args) = statement(&self.select());
        sqlx::query_with(sql, args)
            .fetch_optional(db)
            .await?
            .as_ref()
            .map(|row| self.build(row))
            .transpose()
            .map(|value| value.unwrap_or(Value::Null))
    }
}
macro_rules! shape {
    ($source:literal $(, $name:literal => $direction:ident)* ; $($key:ident:$kind:ident),+ $(,)?) => {
        Shape {
            source:$source, order:&[$(($name,Order::$direction),)*], academy:false,
            fields: &[$((stringify!($key),Kind::$kind),)*],
        }
    };
}
macro_rules! course {
    () => {shape!("ws_course_base";
        id:Text,organisation_id:Text,internal:Flag,writable:Flag,manager:Flag,teacher:Flag,
        client:Flag,learner:Flag,standard:Flag,premium:Flag,disclosed:Flag,staff:Flag,
        title:Text,description:Text,syllabus:Text,time_zone:Text,venue:Text,
        delivery_type:Text,organisation_name:Text,exam_required:Flag
    )};
}
pub(super) const COURSE: Shape = course!();
pub(super) const ACADEMY: Shape = Shape {
    academy: true,
    ..COURSE
};

// Navigation never needs the description, venue or delivery details.
// Keep the long syllabus out of the default and compact response paths.
macro_rules! navigation {
    ($($extra:ident:$kind:ident),*) => {shape!("ws_course_base";
        internal:Flag,manager:Flag,teacher:Flag,learner:Flag,client:Flag,staff:Flag,
        premium:Flag,exam_required:Flag $(,$extra:$kind)*
    )};
}
pub(super) const ACCESS: Shape = navigation!();
pub(super) const NAVIGATION: Shape =
    navigation!(id:Text,title:Text,time_zone:Text,organisation_name:Text);
pub(super) const SYLLABUS: Shape =
    navigation!(id:Text,title:Text,time_zone:Text,organisation_name:Text,syllabus:Text);

macro_rules! catalogue {
    ($($extra:ident:$kind:ident),*) => {shape!(
        "ws_catalogue_index";
        id:Text,title:Text,time_zone:Text,organisation_name:Text,starts_at:Time,
        premium:Flag $(,$extra:$kind)*
    )};
}
pub(super) const CARDS: Shape = catalogue!();
pub(super) const CATALOGUE: Shape =
    catalogue!(learner:Flag,description:Text,syllabus:Text,venue:Text,delivery_type:Text);

pub(super) const DETAILS: Shape = shape!("ws_detail_facts";
    learner_status:Text,inherited:Flag,settings_version:Integer,url:Text,
    link_version:Integer,company_platform:Flag,training_block_job_id:Text,exam_version:Integer,visible_from:Time
);
pub(super) const SESSIONS: Shape = shape!("ws_session_facts", "starts_at" => Asc, "id" => Asc;
    id:Text,starts_at:Time,ends_at:Time,attendance:Text,minutes:Integer,version:Integer,personal_register_status:Text
);
pub(super) const FILES: Shape = shape!("ws_files", "hidden" => Asc, "created_at" => Asc, "id" => Asc;
    id:Text,name:Text,version_id:Text,version:Integer,sha256:Text,ownership_kind:Text,category:Text,
    audience:Text,acknowledged:Flag,hidden:Flag,can_remove:Flag
);
pub(super) const SHARE: Shape =
    shape!("ws_share", "name" => Asc, "id" => Asc;id:Text,name:Text,version:Integer);
pub(super) const PREPARATION: Shape = shape!("ws_preparation", "id" => Asc;
    id:Text,label:Text,done:Flag,client_visible:Flag,version:Integer
);
pub(super) const QUESTIONS: Shape = shape!("ws_questions", "created_at" => Asc;
    id:Text,body:Text,answer:Text,version:Integer,mine:Flag
);
pub(super) const NOTEBOOK: Shape = shape!("ws_notebook";body:Text,version:Integer);
pub(super) const FEEDBACK: Shape =
    shape!("ws_feedback";rating:Integer,comment:Text,version:Integer);
pub(super) const AUDIT: Shape = shape!("ws_audit", "created_at" => Desc;
    id:Text,user_id:Text,session_id:Text,reason:Text,old_state:Document,new_state:Document,created_at:Time
);
pub(super) const COMPLETION: Shape = shape!("ws_completion";id:Text,created_at:Time);
pub(super) async fn repeat(db: &mut PgConnection) -> Result<Value> {
    let (sql, args) = statement(&repeat_query());
    let Some(row) =
        crate::invoice_repository::ordered_rows::earliest_row(db, sqlx::query_with(sql, args))
            .await?
    else {
        return Ok(Value::Null);
    };
    let sessions: Option<&str> = row.try_get("sessions")?;
    let sessions = sessions
        .map(serde_json::from_str::<Value>)
        .transpose()
        .map_err(|_| INVALID)?;
    Ok(json!({"id":row.try_get::<&str,_>("id")?, "sessions":sessions}))
}
pub(super) const EXAMS: Shape = shape!("ws_exam_files", "created_at" => Asc, "id" => Asc;
    id:Text,name:Text,version_id:Text,version:Integer,audience:Text,can_remove:Flag
);
pub(super) const CONTACTS: Shape = shape!("ws_contact_facts";
    id:Text,name:Text,email:Text,phone:Text,selected:Flag,active:Flag,configured:Flag,preferred:Flag
);
pub(super) const ROSTER: Shape = shape!("ws_roster";
    user_id:Text,name:Text,status:Text,completion_id:Text
);
pub(super) const REGISTER: Shape = shape!("ws_register";
    user_id:Text,session_id:Text,state:Text,minutes:Integer,version:Integer
);
pub(super) const QUIZ: Shape = shape!("ws_quiz_settings";
    version:Integer,published:Flag,pass_percent:Integer,max_attempts:Integer,draw_count:Integer
);
pub(super) const PROMPTS: Shape = shape!("ws_prompt_facts_v2";
    prompt:Document,options:Document,correct:Document,question_id:Text,revision:Integer,h5p_attribution:Document,position:Integer
);

impl Shape {
    fn select(&self) -> SelectStatement {
        let mut q = Query::select();
        q.from_as(("private", self.source), "c");
        for &(name, kind) in self.fields {
            let column = Expr::col(("c", name));
            q.expr_as(
                match kind {
                    Kind::Flag => column,
                    Kind::Integer => column.cast_as("bigint"),
                    _ => column.cast_as("text"),
                },
                name,
            );
        }
        for (name, direction) in self.order {
            q.order_by(("c", *name), direction.clone());
        }
        if self.academy {
            q.and_where(Expr::col("internal").not())
                .and_where(Expr::col("standard"))
                .and_where(Expr::col("writable"));
        }
        q
    }

    fn catalogue(
        &self,
        at: Option<String>,
        key: Option<&str>,
        search: &str,
        limit: u64,
    ) -> SelectStatement {
        let mut q = self.select();
        let starts = Expr::col(("c", "starts_at"));
        if let Some(key) = key {
            let later = Expr::col(("c", "id")).gt(uuid(key));
            // Undated courses sort last. Once the cursor is undated, only the UUID advances.
            let after = match at {
                None => starts.clone().is_null().and(later),
                Some(at) => {
                    let time = Expr::val(at).cast_as("text").cast_as("timestamptz");
                    starts
                        .clone()
                        .is_null()
                        .or(starts.clone().lt(time.clone()))
                        .or(starts.eq(time).and(later))
                }
            };
            q.and_where(after);
        }
        if !search.is_empty() {
            let contains = |col: (&'static str, &'static str)| {
                Expr::from(
                    Func::cust("strpos")
                        .arg(Func::lower(Expr::col(col)))
                        .arg(search.to_owned()),
                )
                .gt(0)
            };
            let teacher = Query::select()
                .column("course_id")
                .from_as(("private", "ws_catalogue_teachers"), "t")
                .and_where(Expr::col(("t", "course_id")).equals(("c", "id")))
                .and_where(contains(("t", "display_name")))
                .take();
            q.and_where(
                contains(("c", "title"))
                    .or(contains(("c", "organisation_name")))
                    .or(Expr::exists(teacher)),
            );
        }
        q.order_by_with_nulls(("c", "starts_at"), Order::Desc, NullOrdering::Last)
            .order_by(("c", "id"), Order::Asc)
            .limit(limit)
            .take()
    }
    pub(super) async fn page(
        &self,
        db: &mut PgConnection,
        at: Option<String>,
        key: Option<&str>,
        search: &str,
        limit: u64,
    ) -> Result<Vec<PgRow>> {
        let (sql, args) = statement(&self.catalogue(at, key, search, limit));
        Ok(sqlx::query_with(sql, args).fetch_all(db).await?)
    }
}

fn repeat_query() -> SelectStatement {
    Query::select()
        .expr_as(text("id"), "id")
        .expr_as(text("created_at"), "created_at")
        .expr_as(text("sessions"), "sessions")
        .from(("private", "ws_repeat_candidates"))
        .take()
}
fn draw_query(attempt: i32) -> SelectStatement {
    Query::select()
        .expr(text("request_id"))
        .expr(Expr::col("positions").cast_as("int[]"))
        .from(("private", "ws_pending_draws"))
        .and_where(Expr::col("attempt_number").eq(attempt))
        .limit(2)
        .take()
}
pub(super) async fn draws(db: &mut PgConnection, attempt: i32) -> Result<Vec<(String, Vec<i32>)>> {
    let (sql, args) = statement(&draw_query(attempt));
    Ok(sqlx::query_as_with(sql, args).fetch_all(db).await?)
}

pub(super) async fn attempts(db: &mut PgConnection) -> Result<Vec<PgRow>> {
    let (sql, args) = statement(
        QUIZ.select()
            .expr_as(Expr::col(("a", "score")).cast_as("int"), "score")
            .column(("a", "passed"))
            .expr_as(Expr::col(("a", "created_at")).cast_as("text"), "created_at")
            .expr_as(Expr::col(("a", "id")).cast_as("text"), "id")
            .join_as(
                JoinType::LeftJoin,
                ("private", "ws_quiz_attempt_facts"),
                "a",
                Expr::val(true),
            )
            .limit(11),
    );
    Ok(sqlx::query_with(sql, args).fetch_all(db).await?)
}
fn prompt_query(request: Option<String>) -> SelectStatement {
    let key = Expr::val(request).cast_as("text").cast_as("uuid");
    let draw = Expr::col("draw_id");
    PROMPTS
        .select()
        .and_where(
            draw.clone()
                .eq(key.clone())
                .or(draw.is_null().and(key.is_null())),
        )
        .limit(21)
        .take()
}
pub(super) async fn prompts(db: &mut PgConnection, request: Option<String>) -> Result<Vec<PgRow>> {
    let (sql, args) = statement(&prompt_query(request));
    Ok(sqlx::query_with(sql, args).fetch_all(db).await?)
}
pub(in crate::invoice_repository) fn allowed(view: &str) -> &'static [&'static str] {
    use std::sync::LazyLock;
    static SQL: LazyLock<[String; 3]> = LazyLock::new(|| {
        [repeat_query(), draw_query(1), prompt_query(None)].map(|q| q.build(PostgresQueryBuilder).0)
    });
    static S: LazyLock<[&str; 3]> = LazyLock::new(|| [&SQL[0], &SQL[1], &SQL[2]]);
    match view {
        "ws_repeat_candidates" => &S[..1],
        "ws_pending_draws" => &S[1..],
        "ws_prompt_facts_v2" => &S[2..],
        _ => &[],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bind_workspace_draws_without_changing_reader_signatures() {
        use crate::invoice_repository::amendments::revision_statements;
        for (view, query) in [
            ("ws_repeat_candidates", repeat_query()),
            ("ws_pending_draws", draw_query(7)),
            ("ws_pending_draws", prompt_query(None)),
            (
                "ws_prompt_facts_v2",
                prompt_query(Some("draw-probe".to_owned())),
            ),
        ] {
            let (sql, _) = statement(&query);
            assert!(revision_statements(view).contains(&sql.0.as_str()));
            assert!(!sql.0.contains("draw-probe"));
        }
    }

    #[test]
    fn catalogue_binds_cursor_and_search_and_skips_long_card_fields() {
        let term = "probe_%'é";
        for cursor in [None, Some("time-probe".to_owned())] {
            let (sql, _) = statement(&CARDS.catalogue(cursor, Some("key-probe"), term, 41));
            for excluded in [term, "time-probe", "key-probe", "description", "syllabus"] {
                assert!(!sql.0.contains(excluded));
            }
            assert!(sql.0.contains("ws_catalogue_teachers"));
        }
        let (sql, _) = statement(&CATALOGUE.catalogue(None, None, "", 200));
        assert!(sql.0.contains("syllabus"));
        assert!(!sql.0.contains("ws_catalogue_teachers"));
    }
}
