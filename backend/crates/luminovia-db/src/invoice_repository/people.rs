//! Contact visibility, private feedback and course scores are separate scopes.
mod dao;
use super::{
    InvoiceRepository, InvoiceSession, ReadError, arguments, parse_uuid_bytes,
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

super::api_routes::api_routes! {
 PEOPLE_ROUTES,PeopleRequest,people;
 Directory(Directory),"people_directory",false,directory;
 Contact(Contact),"person_contact",false,contact;
 Rating(Person),"person_rating",false,rating;
 Save(Save),"save_person_rating",true,save;
 Overview(Company),"course_instructor_rating_overview",false,overview;
}

#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "PeopleDirectoryInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Directory {
    p_search: Option<String>,
    p_label: Option<String>,
    p_topic_id: Option<String>,
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "PersonContactInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Contact {
    p_user_id: String,
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "PersonRatingInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Person {
    p_person_id: String,
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "SavePersonRatingInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Save {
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
    super::context_dao::named(db, key, id).await?;
    Ok(())
}

async fn active(db: &mut PgConnection) -> Result<()> {
    dao::active(db).await?.ok_or(DENIED)?;
    Ok(())
}

async fn contact(db: &mut PgConnection, p: Contact) -> Result<Value> {
    active(db).await?;
    target(db, "luminovia.people_user", &p.p_user_id).await?;
    let (email, phone) = crate::invoice_repository::projection_dao::people_contacts()
        .record_optional::<(Option<String>, Option<String>)>(db)
        .await?
        .unwrap_or_default();
    Ok(json!({"email":email.filter(|v|!v.is_empty()),"phone":phone.filter(|v|!v.is_empty())}))
}

async fn permissions(db: &mut PgConnection, id: &str) -> Result<(bool, bool)> {
    target(db, "luminovia.people_user", id).await?;
    dao::permissions(db).await?.ok_or(DENIED)
}

async fn authored(db: &mut PgConnection) -> Result<Option<(i32, String)>> {
    Ok(crate::invoice_repository::projection_dao::people_authored()
        .record_optional(db)
        .await?)
}

async fn rating(db: &mut PgConnection, p: Person) -> Result<Value> {
    let (own, allowed) = permissions(db, &p.p_person_id).await?;
    if own {
        let items = crate::invoice_repository::projection_dao::people_received()
            .record_all::<(String, i32, String)>(db)
            .await?;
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
    let updated_at = match prior {
        Some((old, text)) if old == stars && text == comment => return Ok(result),
        Some(_) => Some(jiff::Timestamp::now().to_string()),
        None => None,
    };
    if dao::rate(db, &p.p_person_id, stars, comment, updated_at).await? != 1 {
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
    crate::invoice_repository::row_dao::people_company()
        .optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    let rows = bounded(
        crate::invoice_repository::projection_dao::people_instructor_scores_bounded()
            .record_all::<(String, String, Option<i32>)>(db)
            .await?,
    )?;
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
    let label_key = if label.is_empty() {
        None
    } else {
        Some(crate::invoice_repository::text_case::Case::term(db, label.trim_matches(' ')).await?)
    };
    let rows = dao::directory(db, search, label_key, p.p_topic_id.as_deref()).await?;
    if rows.is_empty() {
        return Ok(json!([]));
    }
    let ids = rows
        .iter()
        .map(|r| r.try_get::<String, _>("id"))
        .collect::<std::result::Result<Vec<_>, _>>()?;
    let observed_at = jiff::Timestamp::now();
    let mut readiness = directory_readiness(db, &ids, observed_at.as_microsecond()).await?;
    let mut topics: HashMap<String, Vec<Value>> = HashMap::new();
    for row in bounded(
        crate::invoice_repository::projection_dao::people_topics_bounded_by_user_id(&ids)
            .row_all(&mut *db)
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
        crate::invoice_repository::projection_dao::people_scores_bounded_by_lecturer_id(&ids)
            .record_all::<(String, i32)>(db)
            .await?,
    )? {
        reviews.entry(id).or_default().add(score);
    }
    let mut list = Vec::with_capacity(rows.len());
    for (row, id) in rows.into_iter().zip(ids) {
        let scores = reviews.remove(&id).unwrap_or_default();
        let subjects = topics.remove(&id).unwrap_or_default();
        let mut item = json!({"id":id,"luminovia_user_id":row.try_get::<Option<String>,_>("luminovia_user_id")?,
 "display_name":row.try_get::<String,_>("display_name")?,"bio_de":row.try_get::<Option<String>,_>("bio_de")?,
 "bio_en":row.try_get::<Option<String>,_>("bio_en")?,"time_zone":row.try_get::<Option<String>,_>("time_zone")?,
 "country":row.try_get::<Option<String>,_>("country")?.unwrap_or_default(),
 "languages":row.try_get::<Option<Vec<String>>,_>("languages")?.unwrap_or_default(),
 "labels":row.try_get::<Option<Vec<String>>,_>("labels")?.unwrap_or_default(),
 "topics":subjects,"rating_average":scores.average().unwrap_or(0.0),"review_count":scores.count});
        if let Some(status) = readiness.remove(&id) {
            item["readiness"] = status;
        }
        list.push(item);
    }
    Ok(Value::Array(list))
}

/// Use one bounded query for the entire page. A current contract is a snapshot,
/// not an authorisation to claim a specific future course.
async fn directory_readiness(
    db: &mut PgConnection,
    ids: &[String],
    now: i64,
) -> Result<HashMap<String, Value>> {
    use super::contracts::{Prerequisites, coverage};
    use sqlx::postgres::PgRow;
    let rows = bounded(
        super::projection_dao::people_readiness_by_user_id(ids)
            .row_all(db)
            .await?,
    )?;
    let mut by_person: HashMap<String, Vec<PgRow>> = HashMap::new();
    for row in rows {
        by_person
            .entry(row.try_get("user_id")?)
            .or_default()
            .push(row);
    }
    let mut results = HashMap::with_capacity(by_person.len());
    for (user, versions) in by_person {
        let row = versions.first().ok_or(INVALID)?;
        let confirmed = row.try_get::<bool, _>("confirmed")?;
        let setup = confirmed && !row.try_get::<bool, _>("pending")?;
        let requirements = Prerequisites::person(row)?;
        let booking = if !setup {
            "setup"
        } else if row.try_get::<bool, _>("admin")? || requirements == Prerequisites::Exempt {
            "ready"
        } else if requirements == Prerequisites::MissingCv {
            "cv"
        } else if row.try_get::<Option<&str>, _>("id")?.is_none()
            || coverage(&versions, now, now)?.is_none()
        {
            "contract"
        } else {
            "ready"
        };
        results.insert(
            user,
            json!({
                "confirmed_after_invite": row.try_get::<Option<bool>, _>("confirmed_after_invite")?,
                "setup": setup,
                "booking": booking,
            }),
        );
    }
    Ok(results)
}
