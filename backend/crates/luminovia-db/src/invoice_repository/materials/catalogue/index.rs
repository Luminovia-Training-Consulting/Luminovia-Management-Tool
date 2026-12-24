//! A source already belongs to the actor's current organisation and excludes
//! the target course. Read only the current published revision of each one.
//! Serde skips lesson bodies, blocks and resource identifiers entirely.
use super::*;
use crate::invoice_repository::text_case::Case;
use std::{collections::BinaryHeap, sync::Arc};

const PAGE: usize = 20;
// Titles are limited after trimming on write. Also bound retained bytes so
// padding in many otherwise valid revisions cannot exhaust the process.
const RETAINED_BYTES: usize = 32 * 1024 * 1024;

#[derive(Deserialize)]
struct Content {
    modules: Vec<Module>,
}
#[derive(Deserialize)]
struct Module {
    title: String,
    #[serde(default)]
    archived: bool,
    lessons: Vec<Lesson>,
}
#[derive(Deserialize)]
struct Lesson {
    id: String,
    title: String,
    #[serde(default)]
    archived: bool,
}

// The first sort key is the course title, supplied in storage order. Within
// an equal-title group compare module, lesson, source UUID and lesson ID in
// that order. In particular, do not exhaust one course before looking at
// another run of the same course.
#[derive(PartialEq, Eq, PartialOrd, Ord)]
struct Hit {
    module_title: Arc<str>,
    title: String,
    source_run_id: String,
    lesson_id: String,
    source_version: i32,
}

impl Hit {
    fn bytes(&self) -> usize {
        self.module_title.len() + self.title.len() + self.source_run_id.len() + self.lesson_id.len()
    }
}

#[derive(Default)]
struct Results {
    course: String,
    skip: usize,
    group: BinaryHeap<Hit>,
    retained: usize,
    items: Vec<Value>,
}

impl Results {
    fn finish_group(&mut self) {
        self.retained = 0;
        for hit in std::mem::take(&mut self.group).into_sorted_vec() {
            if self.skip > 0 {
                self.skip -= 1;
            } else {
                self.items.push(json!({
                    "source_run_id":hit.source_run_id,
                    "course_title":self.course,
                    "source_version":hit.source_version,
                    "module_title":hit.module_title.as_ref(),
                    "title":hit.title,
                    "lesson_id":hit.lesson_id,
                }));
            }
        }
    }

    fn add(&mut self, source: &dao::Payload, search: &str, policy: Case) -> Result<bool> {
        let course = source.title.as_str();
        if self.course != course {
            self.finish_group();
            if self.items.len() > PAGE {
                return Ok(false);
            }
            self.course = course.to_owned();
        }

        let content: Content = serde_json::from_str(source.body()?).map_err(|_| INVALID)?;
        if content.modules.len() > validate::MODULES {
            return Err(INVALID);
        }
        let course_matches = search.is_empty() || policy.lower(course).contains(search);
        let capacity = self.skip + PAGE + 1 - self.items.len();
        for module in content.modules {
            if module.archived {
                continue;
            }
            if module.lessons.len() > validate::LESSONS {
                return Err(INVALID);
            }
            let module_matches = course_matches || policy.lower(&module.title).contains(search);
            let module_title: Arc<str> = module.title.into();
            for lesson in module.lessons {
                if lesson.archived
                    || (!module_matches && !policy.lower(&lesson.title).contains(search))
                {
                    continue;
                }
                let hit = Hit {
                    module_title: Arc::clone(&module_title),
                    title: lesson.title,
                    source_run_id: source.id.clone(),
                    lesson_id: lesson.id,
                    source_version: source.version,
                };
                self.retained += hit.bytes();
                self.group.push(hit);
                if self.group.len() > capacity {
                    self.retained -= self.group.pop().ok_or(INVALID)?.bytes();
                }
                if self.retained > RETAINED_BYTES {
                    return Err(ReadError::TooLarge);
                }
            }
        }
        Ok(true)
    }
}

pub(super) async fn list(db: &mut PgConnection, search: &str, offset: i32) -> Result<Value> {
    let policy = if search.is_empty() {
        Case::Ascii
    } else {
        Case::load(db).await?
    };
    let mut results = Results {
        skip: offset as usize,
        ..Default::default()
    };
    // Keep pages bounded and resume on the same database-collated title and UUID.
    let mut after = None;
    let mut scanned = 0;
    'sources: loop {
        // Keep the database title collation, then read at most eight full
        // curricula at a time in precisely that order.
        let limit = (MAX_PAYMENTS + 1 - scanned).min(64);
        let batch = dao::sources(db, after.as_ref(), limit as u64).await?;
        if batch.is_empty() {
            break;
        }
        let last = batch.len() < limit;
        after = batch.last().cloned();
        let ids = batch.iter().map(|(id, _)| id.as_str()).collect::<Vec<_>>();
        let mut selected = dao::versions(db, &ids).await?;
        for chunk in ids.chunks(dao::BATCH) {
            let numbers = chunk
                .iter()
                .map(|id| selected.remove(*id).flatten().ok_or(CONFLICT))
                .collect::<Result<Vec<_>>>()?;
            for source in dao::payloads(db, chunk, &numbers).await? {
                scanned += 1;
                if scanned > MAX_PAYMENTS {
                    return Err(ReadError::TooLarge);
                }
                if !results.add(&source, search, policy)? {
                    break 'sources;
                }
            }
        }
        if last {
            break;
        }
    }
    results.finish_group();
    let next = (results.items.len() > PAGE && offset <= 9980).then_some(offset + 20);
    results.items.truncate(PAGE);
    Ok(json!({"items":results.items,"next_offset":next}))
}

#[test]
fn same_title_courses_interleave_visible_lessons_and_keep_their_revisions() {
    let mut results = Results::default();
    for (id, version, title) in [("one", 4, "Zulu"), ("two", 7, "Alpha")] {
        let source = dao::Payload {
            id: id.into(),
            version,
            title: "Shared course".into(),
            content: Some(
                json!({"modules":[{"title":"Topic","lessons":[
                    {"id":"archived", "title":"Hidden", "archived":true},
                    {"id":"visible", "title":title}
                ]}]})
                .to_string(),
            ),
        };
        assert!(matches!(results.add(&source, "", Case::Ascii), Ok(true)));
    }
    results.finish_group();
    assert_eq!(results.items.len(), 2);
    assert_eq!(results.items[0]["source_run_id"], "two");
    assert_eq!(results.items[0]["source_version"], 7);
    assert_eq!(results.items[1]["source_run_id"], "one");
    assert_eq!(results.items[1]["source_version"], 4);
}

#[test]
fn oversized_prefetch_only_fails_if_the_page_reaches_it() {
    let source = dao::Payload {
        id: "next".into(),
        title: "Next course".into(),
        version: 1,
        content: None,
    };
    let mut results = Results::default();
    results.items.resize(PAGE + 1, Value::Null);
    assert!(matches!(results.add(&source, "", Case::Ascii), Ok(false)));
    assert!(matches!(
        Results::default().add(&source, "", Case::Ascii),
        Err(ReadError::TooLarge)
    ));
}
