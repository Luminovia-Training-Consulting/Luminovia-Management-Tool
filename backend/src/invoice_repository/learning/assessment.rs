//! Suppress small populations separately for each measure. Never derive
//! disclosure eligibility from the overall enrolment count.
use super::{HashMap, HashSet, MAX_PAYMENTS, PgConnection, ReadError, Value, bounded, json};
const MIN: usize = 3;
const QUIZ: &str = "select run_id::text,user_id::text,score,passed from private.learning_quizzes where run_id=any($1::text[]::uuid[]) limit $2";
const GRADES: &str = "select run_id::text,grade_percent from private.learning_grades where run_id=any($1::text[]::uuid[]) limit $2";
const SUBMISSIONS: &str = "select run_id::text,user_id::text,state::text from private.learning_submissions where run_id=any($1::text[]::uuid[]) limit $2";
const DECISIONS: &str = "select run_id::text,user_id::text,competency_id::text from private.learning_decisions where run_id=any($1::text[]::uuid[]) limit $2";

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
        let grades: Vec<(String, Option<i32>)> = bounded(
            sqlx::query_as(GRADES)
                .bind(ids)
                .bind(limit)
                .fetch_all(&mut *db)
                .await?,
        )?;
        for (id, score) in grades {
            let a = data.get_mut(&id).ok_or(ReadError::Invalid)?;
            a.grades += 1;
            if let Some(s) = score {
                a.numeric.add(s)?;
            }
        }
        let submissions: Vec<(String, String, Option<String>)> = bounded(
            sqlx::query_as(SUBMISSIONS)
                .bind(ids)
                .bind(limit)
                .fetch_all(&mut *db)
                .await?,
        )?;
        for (id, user, state) in submissions {
            let a = data.get_mut(&id).ok_or(ReadError::Invalid)?;
            a.submissions += 1;
            a.submitters.insert(user.clone());
            if state.as_deref() == Some("released") {
                a.released += 1;
                a.reviewed.insert(user);
            }
        }
        let decisions: Vec<(String, String, String)> = bounded(
            sqlx::query_as(DECISIONS)
                .bind(ids)
                .bind(limit)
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
