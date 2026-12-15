//! Static, allowlisted columns for each workspace response. Each field has
//! one SQL transport type and one wire decoder. Extra columns added to a
//! protected view cannot silently appear in the browser's response.
use super::{INVALID, Result, Value, json};
use crate::invoice_repository::records::instant;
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
    pub(super) query: &'static str,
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
        let mut stream = sqlx::query(self.query).fetch(db);
        let mut items = Vec::new();
        while let Some(row) = std::future::poll_fn(|cx| stream.as_mut().poll_next(cx)).await {
            items.push(self.build(&row?)?);
        }
        Ok(items)
    }
    pub(super) async fn one(&self, db: &mut PgConnection) -> Result<Value> {
        sqlx::query(self.query)
            .fetch_optional(db)
            .await?
            .as_ref()
            .map(|row| self.build(row))
            .transpose()
            .map(|value| value.unwrap_or(Value::Null))
    }
}
macro_rules! cast {
    (Flag) => {
        ""
    };
    (Integer) => {
        "::bigint"
    };
    ($other:ident) => {
        "::text"
    };
}
macro_rules! shape {
    ($tail:expr; $first:ident:$start:ident $(,$key:ident:$kind:ident)* $(,)?) => {
        Shape {
            query: concat!("select ", stringify!($first), cast!($start), $(",",stringify!($key),cast!($kind),)* $tail),
            fields: &[(stringify!($first),Kind::$start), $((stringify!($key),Kind::$kind),)*],
        }
    };
}
macro_rules! course {
    ($scope:literal) => {shape!(concat!(" from private.ws_course_base c",$scope);
        id:Text,organisation_id:Text,internal:Flag,writable:Flag,manager:Flag,teacher:Flag,
        client:Flag,learner:Flag,standard:Flag,premium:Flag,disclosed:Flag,staff:Flag,
        title:Text,description:Text,syllabus:Text,time_zone:Text,venue:Text,
        delivery_type:Text,organisation_name:Text,exam_required:Flag
    )};
}
pub(super) const COURSE: Shape = course!("");
pub(super) const ACADEMY: Shape = course!(" where not internal and standard and writable");

// Navigation never needs the description, venue or delivery details.
// Keep the long syllabus out of the default and compact response paths.
macro_rules! navigation {
    ($($extra:ident:$kind:ident),*) => {shape!(" from private.ws_course_base";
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
        " from private.ws_catalogue_index c
         where ($2::text is null or (c.starts_at is null and ($1::text is not null or c.id>$2::text::uuid))
         or c.starts_at<$1::text::timestamptz or (c.starts_at=$1::text::timestamptz and c.id>$2::text::uuid))
         and ($3='' or strpos(lower(c.title),$3)>0 or strpos(lower(c.organisation_name),$3)>0
         or exists(select from private.ws_catalogue_teachers t
                   where t.course_id=c.id and strpos(lower(t.display_name),$3)>0))
         order by c.starts_at desc nulls last,c.id limit $4";
        id:Text,title:Text,time_zone:Text,organisation_name:Text,starts_at:Time,
        premium:Flag $(,$extra:$kind)*
    )};
}
pub(super) const CARDS: Shape = catalogue!();
pub(super) const CATALOGUE: Shape =
    catalogue!(learner:Flag,description:Text,syllabus:Text,venue:Text,delivery_type:Text);

pub(super) const DETAILS: Shape = shape!(" from private.ws_detail_facts";
    learner_status:Text,inherited:Flag,settings_version:Integer,url:Text,
    link_version:Integer,company_platform:Flag,training_block_job_id:Text,exam_version:Integer,visible_from:Time
);
pub(super) const SESSIONS: Shape = shape!(" from private.ws_session_facts s order by s.starts_at,s.id";
    id:Text,starts_at:Time,ends_at:Time,attendance:Text,minutes:Integer,version:Integer,personal_register_status:Text
);
pub(super) const FILES: Shape = shape!(" from private.ws_files f order by f.hidden,f.created_at,f.id";
    id:Text,name:Text,version_id:Text,version:Integer,sha256:Text,ownership_kind:Text,category:Text,
    audience:Text,acknowledged:Flag,hidden:Flag,can_remove:Flag
);
pub(super) const SHARE: Shape =
    shape!(" from private.ws_share f order by f.name,f.id";id:Text,name:Text,version:Integer);
pub(super) const PREPARATION: Shape = shape!(" from private.ws_preparation p order by p.id";
    id:Text,label:Text,done:Flag,client_visible:Flag,version:Integer
);
pub(super) const QUESTIONS: Shape = shape!(" from private.ws_questions q order by q.created_at";
    id:Text,body:Text,answer:Text,version:Integer,mine:Flag
);
pub(super) const NOTEBOOK: Shape = shape!(" from private.ws_notebook";body:Text,version:Integer);
pub(super) const FEEDBACK: Shape =
    shape!(" from private.ws_feedback";rating:Integer,comment:Text,version:Integer);
pub(super) const AUDIT: Shape = shape!(" from private.ws_audit a order by a.created_at desc";
    id:Text,user_id:Text,session_id:Text,reason:Text,old_state:Document,new_state:Document,created_at:Time
);
pub(super) const COMPLETION: Shape = shape!(" from private.ws_completion";id:Text,created_at:Time);
pub(super) async fn repeat(db: &mut PgConnection) -> Result<Value> {
    let Some(row) =
        crate::invoice_repository::ordered_rows::earliest_row(db, sqlx::query(super::REPEAT_QUERY))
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
pub(super) const EXAMS: Shape = shape!(" from private.ws_exam_files d order by d.created_at,d.id";
    id:Text,name:Text,version_id:Text,version:Integer,audience:Text,can_remove:Flag
);
pub(super) const CONTACTS: Shape = shape!(" from private.ws_contact_facts";
    id:Text,name:Text,email:Text,phone:Text,selected:Flag,active:Flag,configured:Flag,preferred:Flag
);
pub(super) const ROSTER: Shape = shape!(" from private.ws_roster";
    user_id:Text,name:Text,status:Text,completion_id:Text
);
pub(super) const REGISTER: Shape = shape!(" from private.ws_register";
    user_id:Text,session_id:Text,state:Text,minutes:Integer,version:Integer
);
pub(super) const QUIZ: Shape = shape!(",a.score::int,a.passed,a.created_at::text,a.id::text from private.ws_quiz_settings q
    left join private.ws_quiz_attempt_facts a on true limit 11";
    version:Integer,published:Flag,pass_percent:Integer,max_attempts:Integer,draw_count:Integer
);
pub(super) const PROMPTS: Shape = shape!(" from private.ws_prompt_facts_v2 where draw_id is not distinct from $1::text::uuid limit 21";
    prompt:Document,options:Document,correct:Document,question_id:Text,revision:Integer,h5p_attribution:Document,position:Integer
);
