use crate::reader_scope::lecturer;
use sea_query::{Expr, ExprTrait, SelectStatement};

pub(super) fn lecturers() -> SelectStatement {
    let target_admin = Expr::exists(
        sea_query::Query::select()
            .expr(Expr::val(1))
            .from_as(("public", "user_roles"), "u")
            .and_where(Expr::col(("u", "user_id")).equals(("p", "id")))
            .and_where(Expr::col(("u", "role")).is_in(["admin", "management"]))
            .take(),
    );
    super::branch(
        ("public", "profiles"),
        "p",
        Expr::col(("p", "display_name")).cast_as("text"),
        super::nullable_label(),
    )
    .and_where(Expr::col(("a", "kind")).eq("lecturer"))
    .and_where(Expr::col(("a", "users")).and(Expr::col(("a", "roles"))))
    .and_where(Expr::col(("p", "active")))
    .and_where(Expr::col(("p", "id")).ne(Expr::col(("a", "id"))))
    .and_where(lecturer(("p", "id")))
    .and_where(Expr::col(("a", "admin")).or(Expr::col(("a", "management")).and(target_admin.not())))
    .take()
}
