use super::{Projection, commands::Commands};
use crate::commands::setting;
use sea_query::{Expr, ExprTrait, Func, Query};
use std::io::{self, Write};

#[path = "course_series/calendar.rs"]
mod calendar;
#[path = "course_series/copy.rs"]
mod copy;
#[path = "course_series/write.rs"]
mod write;
#[path = "course_series/write_plan.rs"]
mod write_plan;

pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!("calendar_actor", calendar::calendar_actor()),
    built_view!("calendar_runs", calendar::calendar_runs()),
    built_view!("calendar_receipt", calendar::calendar_receipt()),
    built_view!("calendar_details", calendar::calendar_details()),
    built_view!("calendar_history", calendar::calendar_history()),
    built_view!("calendar_recorded", calendar::calendar_recorded()),
    built_view!("copy_source", copy::copy_source()),
    // These views retain inert JSON columns in their deployed positions.
    built_view!("copy_template", copy::copy_template()),
    built_view!("copy_tasks", copy::copy_tasks()),
    built_view!("copy_slots", copy::copy_slots()),
    built_view!("copy_offers", copy::copy_offers()),
    built_view!("copy_versions", copy::copy_versions()),
];

fn text_pin(column: Expr, name: &'static str) -> Expr {
    column.cast_as("text").eq(setting(name))
}

fn uuid_array(value: Expr) -> Expr {
    Func::cust("pg_catalog.array_append")
        .arg(Expr::val("{}").cast_as("uuid[]"))
        .arg(value)
        .into()
}

fn active_actor() -> Expr {
    Expr::exists(
        Query::select()
            .expr(1)
            .from(("private", "calendar_actor"))
            .and_where(Expr::col("active"))
            .take(),
    )
}

pub(super) fn commands(c: &mut Commands<'_, impl Write>) -> io::Result<()> {
    write_plan::commands(c)?;
    write::commands(c)
}
