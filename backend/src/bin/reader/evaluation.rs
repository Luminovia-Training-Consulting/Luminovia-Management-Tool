//! Course membership and version-scoped persistence for evaluations and reviews.
use super::Projection;
#[path = "evaluation/people.rs"]
mod people;
#[path = "evaluation/review.rs"]
mod review;
#[path = "evaluation/scope.rs"]
mod scope;
#[path = "evaluation/write.rs"]
mod write;

pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!("evaluation_courses", scope::evaluation_courses()),
    built_view!("evaluation_slots", scope::evaluation_slots()),
    built_view!("evaluation_lecturers", scope::evaluation_lecturers()),
    built_view!("evaluation_participants", people::evaluation_participants()),
    built_view!("evaluation_classes", people::evaluation_classes()),
    built_view!("evaluation_ratings", people::evaluation_ratings()),
    built_view!("review_courses", review::review_courses()),
    built_view!("review_teachers", review::review_teachers()),
    built_view!("review_dates", review::review_dates()),
    built_view!("review_mine", review::review_mine()),
];

pub(super) fn commands(
    c: &mut crate::commands::Commands<'_, impl std::io::Write>,
) -> std::io::Result<()> {
    write::commands(c)
}
