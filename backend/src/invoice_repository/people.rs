//! Contact visibility, private feedback and course scores are separate scopes.
use super::{
    InvoiceRepository, InvoiceSession, MAX_PAYMENTS, ReadError, arguments, parse_uuid_bytes,
    period::{bounded, stamp},
};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{PgConnection, Row};
use std::collections::HashMap;

type Result<T> = std::result::Result<T, ReadError>;
const INVALID: ReadError = ReadError::Invalid;
const DENIED: ReadError = ReadError::Denied;
const BAD: ReadError = ReadError::BadRequest;
const LIMIT: i64 = MAX_PAYMENTS as i64 + 1;

super::api_routes::api_routes! {
 PEOPLE_ROUTES,PeopleRequest,people;
 Directory(Directory),"people_directory",false,directory;
 Contact(Contact),"person_contact",false,contact;
 Rating(Person),"person_rating",false,rating;
 Save(Save),"save_person_rating",true,save;
 Overview(Company),"course_instructor_rating_overview",false,overview;
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Directory {
    p_search: Option<String>,
    p_label: Option<String>,
    p_topic_id: Option<String>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Contact {
    p_user_id: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Person {
    p_person_id: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Save {
    p_person_id: String,
    p_stars: i32,
    p_comment: Option<String>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Company {
    p_organisation_id: String,
}

async fn target(db: &mut PgConnection, key: &str, id: &str) -> Result<()> {
    parse_uuid_bytes(id).map_err(|_| BAD)?;
    sqlx::query("select set_config($1,$2,true)")
        .bind(key)
        .bind(id)
        .execute(db)
        .await?;
    Ok(())
}

async fn active(db: &mut PgConnection) -> Result<()> {
    sqlx::query("select id from private.reader_identity where operational")
        .fetch_optional(db)
        .await?
        .ok_or(DENIED)?;
    Ok(())
}

async fn contact(db: &mut PgConnection, p: Contact) -> Result<Value> {
    active(db).await?;
    target(db, "luminovia.people_user", &p.p_user_id).await?;
    let (email, phone) = sqlx::query_as::<_, (Option<String>, Option<String>)>(
        "select email::text,phone::text from private.people_contacts",
    )
    .fetch_optional(db)
    .await?
    .unwrap_or_default();
    Ok(json!({"email":email.filter(|v|!v.is_empty()),"phone":phone.filter(|v|!v.is_empty())}))
}

async fn permissions(db: &mut PgConnection, id: &str) -> Result<(bool, bool)> {
    target(db, "luminovia.people_user", id).await?;
    sqlx::query_as("select id=target,exists(select from private.people_rateable) from private.people_rating_actor").fetch_optional(db).await?.ok_or(DENIED)
}

async fn authored(db: &mut PgConnection) -> Result<Option<(i32, String)>> {
    Ok(
        sqlx::query_as("select stars::int,comment from private.people_authored")
            .fetch_optional(db)
            .await?,
    )
}

async fn rating(db: &mut PgConnection, p: Person) -> Result<Value> {
    let (own, allowed) = permissions(db, &p.p_person_id).await?;
    if own {
        let items=sqlx::query_as::<_,(String,i32,String)>("select id::text,stars::int,comment from private.people_received order by updated_at desc,id desc limit 30").fetch_all(db).await?;
        let received: Vec<_> = items
            .into_iter()
            .map(|(id, stars, comment)| json!({"id":id,"stars":stars,"comment":comment}))
            .collect();
        return Ok(json!({"stars":null,"comment":"","received":received}));
    }
    if !allowed {
        return Ok(Value::Null);
    }
    Ok(match authored(db).await? {
        Some((stars, comment)) => json!({"stars":stars,"comment":comment}),
        None => json!({"stars":null,"comment":""}),
    })
}

async fn save(db: &mut PgConnection, p: Save) -> Result<Value> {
    if !permissions(db, &p.p_person_id).await?.1 {
        return Err(DENIED);
    }
    let stars = p.p_stars;
    let comment = p.p_comment.as_deref().unwrap_or("").trim_matches(' ');
    if !(1..=5).contains(&stars) || comment.chars().count() > 2000 || comment.contains('\0') {
        return Err(BAD);
    }
    let result = json!({"stars":stars,"comment":comment});
    let prior = authored(db).await?;
    let updating = prior.is_some();
    let query=match prior{
 Some((old,text)) if old==stars && text==comment=>return Ok(result),
 Some(_)=>"update private.people_write_ratings set stars=$1,comment=$2,updated_at=$4::text::timestamptz
 where author_id=auth.uid() and person_id=$3::text::uuid",
 None=>"insert into private.people_write_ratings(stars,comment,person_id,author_id) values($1,$2,$3::text::uuid,auth.uid())"
 };
    let write = sqlx::query(query)
        .bind(stars)
        .bind(comment)
        .bind(p.p_person_id);
    let write = if updating {
        write.bind(jiff::Timestamp::now().to_string())
    } else {
        write
    };
    if write.execute(db).await?.rows_affected() != 1 {
        return Err(DENIED);
    }
    Ok(result)
}

#[derive(Default)]
struct Scores {
    sum: i64,
    count: i64,
}
impl Scores {
    fn add(&mut self, score: i32) {
        self.sum += i64::from(score);
        self.count += 1;
    }
    fn average(&self) -> Option<f64> {
        (self.count > 0).then(|| self.sum as f64 / self.count as f64)
    }
}

async fn overview(db: &mut PgConnection, p: Company) -> Result<Value> {
    target(db, "luminovia.people_company", &p.p_organisation_id).await?;
    sqlx::query("select id from private.people_company")
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    let rows=bounded(sqlx::query_as::<_,(String,String,Option<i32>)>("select id::text,display_name,score::int from private.people_instructor_scores order by display_name,id limit $1").bind(LIMIT).fetch_all(db).await?)?;
    let mut groups: Vec<(String, String, Scores)> = Vec::new();
    for (id, name, score) in rows {
        if groups.last().is_none_or(|g| g.0 != id) {
            groups.push((id, name, Scores::default()))
        }
        if let Some(value) = score {
            groups.last_mut().ok_or(INVALID)?.2.add(value)
        }
    }
    Ok(Value::Array(groups.into_iter().map(|(id,name,s)|json!({"lecturer_id":id,"lecturer_name":name,"average_score":s.average(),"rating_count":s.count})).collect()))
}

async fn directory(db: &mut PgConnection, p: Directory) -> Result<Value> {
    active(db).await?;
    let search = p.p_search.as_deref().unwrap_or("");
    let label = p.p_label.as_deref().unwrap_or("");
    if search.chars().count() > 100
        || label.chars().count() > 40
        || search.contains('\0')
        || label.contains('\0')
    {
        return Err(BAD);
    }
    if let Some(id) = &p.p_topic_id {
        parse_uuid_bytes(id).map_err(|_| BAD)?;
    }
    let label_key =
        crate::invoice_repository::text_case::Case::term(db, label.trim_matches(' ')).await?;
    let rows=sqlx::query("select s.id::text,s.luminovia_user_id::text,s.display_name,s.bio_de,s.bio_en,
 s.time_zone,s.country,s.languages,s.labels from private.people_staff s
 where ($1::text='' or s.display_name ilike '%'||$1||'%' or s.bio_de ilike '%'||$1||'%' or s.bio_en ilike '%'||$1||'%')
 and ($2::text='' or exists(select from unnest(s.labels) l where lower(l)=$3))
 and ($4::text is null or exists(select from private.people_topics t where t.user_id=s.id and t.id=$4::text::uuid))
 order by s.display_name,s.id limit 200")
 .bind(search).bind(label).bind(label_key).bind(p.p_topic_id).fetch_all(&mut *db).await?;
    if rows.is_empty() {
        return Ok(json!([]));
    }
    let ids = rows
        .iter()
        .map(|r| r.try_get::<String, _>("id"))
        .collect::<std::result::Result<Vec<_>, _>>()?;
    let observed_at = jiff::Timestamp::now();
    let mut topics: HashMap<String, Vec<Value>> = HashMap::new();
    for row in bounded(
        sqlx::query(
            "select user_id::text,id::text,label_de,label_en,kind::text,verified,valid_until::text
 from private.people_topics where user_id=any($1::text[]::uuid[]) order by user_id,id limit $2",
        )
        .bind(&ids)
        .bind(LIMIT)
        .fetch_all(&mut *db)
        .await?,
    )? {
        let current = match row.try_get::<Option<String>, _>("valid_until")?.as_deref() {
            None | Some("infinity") => true,
            Some("-infinity") => false,
            Some(until) => stamp(until)? > observed_at,
        };
        topics.entry(row.try_get("user_id")?).or_default().push(json!({
 "id":row.try_get::<String,_>("id")?,"label_de":row.try_get::<Option<String>,_>("label_de")?,
 "label_en":row.try_get::<Option<String>,_>("label_en")?,"kind":row.try_get::<String,_>("kind")?,
 "verified":current && row.try_get::<bool,_>("verified")?
 }));
    }
    let mut reviews: HashMap<String, Scores> = HashMap::new();
    for (id, score) in bounded(
        sqlx::query_as::<_, (String, i32)>(
            "select lecturer_id::text,rating::int from private.people_scores
 where lecturer_id=any($1::text[]::uuid[]) limit $2",
        )
        .bind(&ids)
        .bind(LIMIT)
        .fetch_all(db)
        .await?,
    )? {
        reviews.entry(id).or_default().add(score);
    }
    let mut list = Vec::with_capacity(rows.len());
    for (row, id) in rows.into_iter().zip(ids) {
        let scores = reviews.remove(&id).unwrap_or_default();
        let subjects = topics.remove(&id).unwrap_or_default();
        list.push(json!({"id":id,"luminovia_user_id":row.try_get::<Option<String>,_>("luminovia_user_id")?,
 "display_name":row.try_get::<String,_>("display_name")?,"bio_de":row.try_get::<Option<String>,_>("bio_de")?,
 "bio_en":row.try_get::<Option<String>,_>("bio_en")?,"time_zone":row.try_get::<Option<String>,_>("time_zone")?,
 "country":row.try_get::<Option<String>,_>("country")?.unwrap_or_default(),
 "languages":row.try_get::<Option<Vec<String>>,_>("languages")?.unwrap_or_default(),
 "labels":row.try_get::<Option<Vec<String>>,_>("labels")?.unwrap_or_default(),
 "topics":subjects,"rating_average":scores.average().unwrap_or(0.0),"review_count":scores.count}));
    }
    Ok(Value::Array(list))
}
