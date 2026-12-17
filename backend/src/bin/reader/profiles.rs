//! Personal data is bound to the current account or a visible profile.
//! Only the account owner receives email. Staff profile details require users.manage.
use super::{Projection, commands::Commands};
use sea_query::{Expr, ExprTrait, Query};
use std::io::{self, Write};

#[path = "profiles/account.rs"]
mod account;
#[path = "profiles/delivery.rs"]
mod delivery;
#[path = "profiles/directory.rs"]
mod directory;
#[path = "profiles/learning.rs"]
mod learning;
#[path = "profiles/write.rs"]
mod write;

fn internal() -> Expr {
    Expr::from(
        Query::select()
            .expr(Expr::col("edition").eq("internal"))
            .from(("private", "reader_installation"))
            .take(),
    )
}

pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!("directory_roles", directory::directory_roles()),
    built_view!("directory_people", directory::directory_people()),
    built_view!("directory_skills", directory::directory_skills()),
    built_view!("directory_topics", directory::directory_topics()),
    built_view!("profiles_account", account::profiles_account()),
    built_view!("profiles_actor", account::profiles_actor()),
    built_view!("profiles_welcome", account::profiles_welcome()),
    built_view!("profiles_target", account::profiles_target()),
    built_view!("profiles_details", account::profiles_details()),
    built_view!("profiles_topics", learning::profiles_topics()),
    built_view!("profiles_delivery", delivery::profiles_delivery()),
    built_view!("profiles_courses", learning::profiles_courses()),
    built_view!("profiles_course_topics", learning::profiles_course_topics()),
];

pub(super) fn commands(c: &mut Commands<'_, impl Write>) -> io::Result<()> {
    write::commands(c)
}
