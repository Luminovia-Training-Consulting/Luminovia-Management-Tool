use crate::commands::{Commands, path, uid};
use sea_query::{Expr, ExprTrait, Query};
use std::io::{self, Write};

fn actor_path(pathname: &'static str) -> Expr {
    Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from(("private", "profiles_actor"))
            .and_where(Expr::col("path").eq(pathname))
            .take(),
    )
}

pub(super) fn commands(c: &mut Commands<'_, impl Write>) -> io::Result<()> {
    c.install_built(
        "profiles_write_",
        actor_path("/rpc/save_profile_details"),
        &[
            (
                "details",
                "user_id,country,languages,teaching_experience,labels,updated_at",
                "public.profile_details",
                Expr::col("user_id").eq(uid()),
                "select,insert(user_id,country,languages,teaching_experience,labels),update(country,languages,teaching_experience,labels,updated_at)",
            ),
            (
                "audit",
                "actor_id,action,resource_id",
                "public.audit_events",
                Expr::col("actor_id")
                    .eq(uid())
                    .and(Expr::col("resource_id").eq(uid()))
                    .and(Expr::col("action").eq("profile.details.saved")),
                "insert",
            ),
        ],
    )?;
    c.install_built(
        "profiles_write_",
        actor_path("/rpc/save_welcome_progress"),
        &[(
            "welcome",
            "user_id,step,status,version,updated_at",
            "private.welcome_progress",
            Expr::col("user_id").eq(uid()),
            "select,insert(user_id,step,status,version),update(step,status,version,updated_at)",
        )],
    )?;
    let profile_access = Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from(("private", "profiles_account"))
            .take(),
    );
    c.install_built(
        "profiles_write_",
        path().eq("/rpc/save_account_profile").and(profile_access),
        &[(
            "account",
            "id,display_name,bio_de,bio_en,phone,time_zone,locale",
            "public.profiles",
            Expr::col("id").eq(uid()).and(Expr::col("active")),
            "select,update(display_name,bio_de,bio_en,phone,time_zone,locale)",
        )],
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn profile_write_commands_keep_exact_path_and_owner_gates() {
        let mut output = Vec::new();
        let mut c = Commands::new(&mut output, Some("reader_fixture"));
        commands(&mut c).unwrap();
        let sql = String::from_utf8(output).unwrap();
        for path in [
            "/rpc/save_profile_details",
            "/rpc/save_welcome_progress",
            "/rpc/save_account_profile",
        ] {
            assert!(sql.contains(path));
        }
        assert!(sql.contains("profile.details.saved"));
        assert!(sql.contains("update(country,languages,teaching_experience,labels,updated_at)"));
        assert!(sql.contains("update(step,status,version,updated_at)"));
        assert!(sql.contains("update(display_name,bio_de,bio_en,phone,time_zone,locale)"));
        assert!(sql.contains("profiles_account"));
    }
}
