use super::{Projection, commands::Commands};
use sea_query::{Expr, ExprTrait, Func, PostgresQueryBuilder, Query};
#[path = "enquiries/views.rs"]
mod views;
#[path = "enquiries/write.rs"]
mod write;
use std::io::{self, Write};
// Website intake is optional on installations that only host the Academy.
pub(super) fn install(out: &mut impl Write, login: &str, writer: Option<&str>) -> io::Result<()> {
    let website_relation = Query::select()
        .expr_as(
            Expr::from(Func::cust("pg_catalog.to_regclass").arg("private.website_enquiries"))
                .is_not_null(),
            "website_relation",
        )
        .to_string(PostgresQueryBuilder);
    writeln!(out, "{website_relation} \\gset\n\\if :website_relation")?;
    for view in PROJECTIONS {
        view.emit(out, login)?;
    }
    let mut access = Commands::new(out, writer);
    write::commands(&mut access)?;
    writeln!(out, r"\endif")
}
const PROJECTIONS: &[Projection] = &[
    built_view!("intake_staff", views::intake_staff()),
    built_view!("intake_clients", views::intake_clients()),
    built_view!("intake_templates", views::intake_templates()),
    built_view!("intake_records", views::intake_records()),
    built_view!("intake_history", views::intake_history()),
    built_view!("intake_detachment", views::intake_detachment()),
];
