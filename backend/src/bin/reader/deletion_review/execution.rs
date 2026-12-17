//! Optional final step after --deletion-all, in the explicit executor installer
//! transaction. Never install the preview role or its command grants on the
//! executor. Reinstalling the preview views alone closes the execution gates.
use std::io::{self, Write};

use super::{digest::Family, preview};
use sea_query::{PostgresQueryBuilder, SelectStatement, UnionType};

#[path = "execution/actors.rs"]
mod actors;
#[path = "execution/context.rs"]
mod context;
#[path = "execution/document.rs"]
mod document;

fn invalid() -> io::Error {
    io::Error::other("unexpected deletion projection template")
}

fn append(
    mut base: SelectStatement,
    branches: impl IntoIterator<Item = SelectStatement>,
) -> String {
    for branch in branches {
        base.union(UnionType::All, branch);
    }
    base.to_string(PostgresQueryBuilder)
}

pub(crate) fn install(
    out: &mut impl Write,
    reviewer: &str,
    worker: &str,
    accounts: bool,
) -> io::Result<()> {
    super::validate(reviewer)?;
    super::validate(worker)?;
    if reviewer == worker {
        return Err(invalid());
    }
    let review_actor = append(preview::review_actor(reviewer), actors::review());
    let other_actor = append(preview::other_actor(reviewer), actors::other(accounts));
    let document_target = append(preview::document_target(), [document::statement()]);
    let check = context::check(reviewer, worker);
    let context = context::statement(worker, accounts).to_string(PostgresQueryBuilder);

    writeln!(
        out,
        r#"
{check};
create or replace view private.deletion_execution_context with(security_barrier=true) as {context};
revoke all on private.deletion_execution_context from public,anon,authenticated,service_role,"{worker}","{reviewer}";

create or replace view private.deletion_review_actor with(security_barrier=true) as {review_actor};
create or replace view private.deletion_other_actor with(security_barrier=true) as {other_actor};
-- The manifest independently verifies both storage fences for each current
-- version against this exact operation before allowing any object removal.

create or replace view private.deletion_document_target with(security_barrier=true) as {document_target};

grant select on private.deletion_visible_room,private.deletion_block_label,
 private.deletion_document_target,private.deletion_keys_saved_job_views,
 private.deletion_keys_wiki_pages,private.deletion_keys_wiki_revisions,
 private.deletion_keys_forum_threads,private.deletion_keys_forum_posts,
 private.deletion_keys_forum_subscriptions,private.deletion_keys_forum_reports,
 private.deletion_keys_forum_post_revisions to "{worker}";
"#
    )?;
    Family::Platform.executor(out, reviewer, worker, accounts)?;
    Family::Other.executor(out, reviewer, worker, accounts)
}
