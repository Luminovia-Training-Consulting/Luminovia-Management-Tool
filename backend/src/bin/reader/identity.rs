//! Scope every projection to the service login AND the same verified Supabase
//! identity. The API never receives a TOTP secret, recovery code or factor ID.
use super::Projection;
use std::io::{self, Write};

pub(super) fn factors(out: &mut impl Write, login: &str) -> io::Result<()> {
    let facts = Projection::new(
        "reader_mfa",
        r#"select
        exists(select from auth.mfa_factors f where f.user_id=auth.uid() and f.factor_type='totp' and f.status='verified') as enrolled,
        exists(select from auth.sessions s join auth.mfa_factors f on f.user_id=s.user_id and f.id=s.factor_id
            where s.user_id=auth.uid() and s.id=(auth.jwt()->>'session_id')::uuid and s.aal='aal2'
            and auth.jwt()->>'aal'='aal2' and (s.not_after is null or s.not_after>statement_timestamp())
            and f.factor_type='totp' and f.status='verified') as verified"#,
    );
    // Older, isolated installations may have neither native auth relation.
    // A verified factor without the sessions table cannot establish AAL2.
    writeln!(
        out,
        r"select to_regclass('auth.mfa_factors') is not null as native_factors,
        to_regclass('auth.sessions') is not null as native_sessions \gset
\if :native_factors
\if :native_sessions"
    )?;
    facts.emit(out, login)?;
    writeln!(out, r"\else")?;
    facts.emit_rows(out,login,"select exists(select from auth.mfa_factors f where f.user_id=auth.uid() and f.factor_type='totp' and f.status='verified') as enrolled,false as verified")?;
    writeln!(
        out,
        r"\endif
\else"
    )?;
    facts.emit_rows(out, login, "select false as enrolled,false as verified")?;
    writeln!(out, r"\endif")
}

pub(super) const PROJECTIONS: &[Projection] = &[
    Projection::new(
        "reader_identity",
        r#"select p.id,
        exists(select from public.user_roles u where u.user_id=p.id and u.role in ('owner','admin','management','lecturer','senior_lecturer','client')) as operational,
        (exists(select from auth.users u where u.id=p.id and u.email_confirmed_at is not null)
        and exists(select from public.user_roles u where u.user_id=p.id and u.role='participant')
        and not exists(select from public.user_roles u where u.user_id=p.id and u.role<>'participant')) as participant,
        exists(select from public.user_roles u where u.user_id=p.id and u.role='guest') as guest
        from public.profiles p cross join private.reader_mfa f
        cross join private.privileged_authenticator_policy policy
        where p.id=(select auth.uid()) and p.active and policy.singleton
        and not exists(select from private.account_password_setup pw where pw.user_id=p.id)
        and (policy.mode='disabled' or not exists(select from public.user_roles u where u.user_id=p.id and u.role in ('owner','admin'))
            or (policy.mode='enrolment' and not f.enrolled) or f.verified)"#,
    ),
    Projection::new(
        "reader_installation",
        r#"select i.edition,s.enabled,l.starts_at,l.expires_at,l.grace_until,
        l.terms->>'release_commit' as licensed_release,a.release_commit as installed_release,l.terms->'modules' modules
        from private.installation_identity i left join private.platform_lms_settings s using(singleton)
        left join private.installation_verified_licence l using(installation_id)
        left join private.academy_course_access a using(installation_id)
        where i.singleton and exists(select from private.reader_identity where operational or participant or (guest and current_setting('request.path',true) in ('/rpc/save_profile_display_name','/rpc/session_directory','/rpc/account_me','/rpc/save_account_profile','/rpc/ui_preferences','/rpc/save_ui_preferences')))"#,
    ),
];
