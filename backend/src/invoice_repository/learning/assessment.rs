//! Suppress small populations separately for each measure. Never derive
//! disclosure eligibility from the overall enrolment count.
use super::{HashMap, HashSet, MAX_PAYMENTS, PgConnection, ReadError, Value, bounded, json};
const MIN: usize = 3;
const QUIZ: &str = "select run_id::text,user_id::text,score,passed from private.learning_quizzes where run_id=any($1::text[]::uuid[]) limit $2";
pub(in crate::invoice_repository) const GRADE_VERSIONS: &str = "select run_id::text,user_id::text,revision from private.learning_grade_history where run_id=any($1::text[]::uuid[])";
pub(in crate::invoice_repository) const REVIEW_VERSIONS: &str = "select run_id::text,attempt_id::text,version from private.learning_submission_history where run_id=any($1::text[]::uuid[])";
pub(in crate::invoice_repository) const GRADES: &str =
    "select g.run_id::text,g.grade_percent from private.learning_grade_history g
 join unnest($1::text[]::uuid[],$2::text[]::uuid[],$3::integer[]) picked(course,person,rev)
 on g.run_id=picked.course and g.user_id=picked.person and g.revision=picked.rev limit $4";
pub(in crate::invoice_repository) const SUBMISSIONS:&str="select s.run_id::text,s.user_id::text,s.state::text from private.learning_submission_history s
 join unnest($1::text[]::uuid[],$2::text[]::uuid[],$3::integer[]) picked(course,attempt,rev)
 on s.run_id=picked.course and s.attempt_id=picked.attempt and s.version is not distinct from picked.rev limit $4";

// Bound distinct grades or attempts, not raw revisions. No historical
// grade or review text enters the metadata stream. A NULL review keeps
// attempts which have no non-draft review in the submission denominator.
async fn latest(
    db: &mut PgConnection,
    statement: &'static str,
    ids: &[String],
) -> Result<(Vec<String>, Vec<String>, Vec<Option<i32>>), ReadError> {
    let mut rows = sqlx::query_as::<_, (String, String, Option<i32>)>(statement)
        .bind(ids)
        .fetch(db);
    let mut current = HashMap::<_, Option<i32>>::new();
    while let Some(row) = std::future::poll_fn(|cx| rows.as_mut().poll_next(cx)).await {
        let (run, key, version) = row?;
        let head = current.entry((run, key)).or_default();
        *head = (*head).max(version);
        if current.len() > MAX_PAYMENTS {
            return Err(ReadError::TooLarge);
        }
    }
    let ((runs, keys), versions): ((Vec<_>, Vec<_>), Vec<_>) = current.into_iter().unzip();
    Ok((runs, keys, versions))
}
pub(in crate::invoice_repository) const PINS: &str = "select run_id::text,revision from private.learning_pin_numbers where run_id=any($1::text[]::uuid[]) limit 50001";
pub(in crate::invoice_repository) const DECISIONS:&str="select run_id::text,user_id::text,competency_id::text from private.learning_pinned_decisions d
 join unnest($1::text[]::uuid[],$3::integer[]) picked(course,rev) on d.run_id=picked.course and d.revision=picked.rev limit $2";

#[derive(Default)]
struct Scores {
    sum: usize,
    count: usize,
}
impl Scores {
    fn add(&mut self, value: i32) -> Result<(), ReadError> {
        if !(0..=100).contains(&value) {
            return Err(ReadError::Invalid);
        }
        self.sum += value as usize;
        self.count += 1;
        Ok(())
    }
    fn average(&self) -> Option<f64> {
        (self.count >= MIN).then(|| ((self.sum * 100 + self.count / 2) / self.count) as f64 / 100.)
    }
}
#[derive(Default)]
struct Assessment {
    quiz: HashMap<String, (i32, bool)>,
    attempts: usize,
    grades: usize,
    numeric: Scores,
    submitters: HashSet<String>,
    submissions: usize,
    reviewed: HashSet<String>,
    released: usize,
    assessed: HashSet<String>,
    decisions: HashSet<(String, String)>,
}
impl Assessment {
    fn render(&self, id: &str) -> Result<Value, ReadError> {
        let mut scores = Scores::default();
        let mut passes = 0;
        for &(best, passed) in self.quiz.values() {
            scores.add(best)?;
            passes += usize::from(passed);
        }
        let quizzes = self.quiz.len() >= MIN;
        let submissions = self.submitters.len() >= MIN;
        let competency = self.assessed.len() >= MIN;
        Ok(json!({"course_id":id,
 "quiz_learners":quizzes.then_some(self.quiz.len()),"quiz_attempts":quizzes.then_some(self.attempts),
 "quiz_passes":quizzes.then_some(passes),"quiz_best_average":scores.average(),
 "published_grades":(self.grades>=MIN).then_some(self.grades),"published_grade_average":self.numeric.average(),
 "submission_learners":submissions.then_some(self.submitters.len()),"submission_attempts":submissions.then_some(self.submissions),
 "released_reviews":(self.reviewed.len()>=MIN).then_some(self.released),
 "competency_learners":competency.then_some(self.assessed.len()),"competency_decisions":competency.then_some(self.decisions.len())}))
    }
}
pub(super) async fn load(db: &mut PgConnection, ids: &[String]) -> Result<Value, ReadError> {
    let mut data: HashMap<_, _> = ids
        .iter()
        .map(|id| (id.clone(), Assessment::default()))
        .collect();
    if !ids.is_empty() {
        let limit = MAX_PAYMENTS as i64 + 1;
        let quizzes: Vec<(String, String, i32, bool)> = bounded(
            sqlx::query_as(QUIZ)
                .bind(ids)
                .bind(limit)
                .fetch_all(&mut *db)
                .await?,
        )?;
        for (id, user, score, passed) in quizzes {
            let a = data.get_mut(&id).ok_or(ReadError::Invalid)?;
            a.attempts += 1;
            let row = a.quiz.entry(user).or_insert((score, passed));
            row.0 = row.0.max(score);
            row.1 |= passed;
        }
        let (runs, keys, versions) = latest(db, GRADE_VERSIONS, ids).await?;
        let expected = runs.len();
        let grades: Vec<(String, Option<i32>)> = bounded(
            sqlx::query_as(GRADES)
                .bind(runs)
                .bind(keys)
                .bind(versions)
                .bind(limit)
                .fetch_all(&mut *db)
                .await?,
        )?;
        if grades.len() != expected {
            return Err(ReadError::Invalid);
        }
        for (id, score) in grades {
            let a = data.get_mut(&id).ok_or(ReadError::Invalid)?;
            a.grades += 1;
            if let Some(s) = score {
                a.numeric.add(s)?;
            }
        }
        let (runs, keys, versions) = latest(db, REVIEW_VERSIONS, ids).await?;
        let expected = runs.len();
        let submissions: Vec<(String, String, Option<String>)> = bounded(
            sqlx::query_as(SUBMISSIONS)
                .bind(runs)
                .bind(keys)
                .bind(versions)
                .bind(limit)
                .fetch_all(&mut *db)
                .await?,
        )?;
        if submissions.len() != expected {
            return Err(ReadError::Invalid);
        }
        for (id, user, state) in submissions {
            let a = data.get_mut(&id).ok_or(ReadError::Invalid)?;
            a.submissions += 1;
            a.submitters.insert(user.clone());
            if state.as_deref() == Some("released") {
                a.released += 1;
                a.reviewed.insert(user);
            }
        }
        let pins =
            super::super::amendments::reduce(db, sqlx::query(PINS).bind(ids), ids.len()).await?;
        let (runs, revisions): (Vec<_>, Vec<_>) = pins.into_iter().unzip();
        let decisions: Vec<(String, String, String)> = bounded(
            sqlx::query_as(DECISIONS)
                .bind(runs)
                .bind(limit)
                .bind(revisions)
                .fetch_all(&mut *db)
                .await?,
        )?;
        for (id, user, competency) in decisions {
            let a = data.get_mut(&id).ok_or(ReadError::Invalid)?;
            a.assessed.insert(user.clone());
            a.decisions.insert((user, competency));
        }
    }
    let courses = ids
        .iter()
        .map(|id| data[id].render(id))
        .collect::<Result<Vec<_>, _>>()?;
    Ok(json!({"metric_version":1,"minimum_learner_count":MIN,"courses":courses}))
}
