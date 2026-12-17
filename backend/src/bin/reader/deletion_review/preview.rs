//! Typed projections for the isolated deletion preview and confirmation role.
use sea_query::SelectStatement;

#[path = "preview/account.rs"]
mod account;
#[path = "preview/actors.rs"]
mod actors;
#[path = "preview/document.rs"]
mod document;
#[path = "preview/fence.rs"]
mod fence;

pub(super) fn review_actor(login: &str) -> SelectStatement {
    actors::review_actor(login)
}

pub(super) fn other_actor(login: &str) -> SelectStatement {
    actors::other_actor(login)
}

pub(super) fn document_target() -> SelectStatement {
    document::document_target()
}

pub(super) fn account_target() -> SelectStatement {
    account::account_target()
}

pub(super) fn account_audit() -> SelectStatement {
    account::account_audit()
}

pub(super) fn account_fence() -> SelectStatement {
    fence::account_fence()
}
