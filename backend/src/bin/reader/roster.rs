//! Company-scoped identities and decisions. A roster manager can see active
//! candidates. A client sees only members and people with a booking history.
use super::{
    Projection,
    commands::{Commands, Definition},
};
pub(super) const PROJECTIONS: &[Projection] = &[
    Projection::new(
        "roster_scope",
        r#"select org.id,priv.manager,m.organisation_id is not null as client,
        i.edition,i.expires_at from public.organisations org cross join private.reader_installation i
        cross join (select exists(select from private.reader_grants where permission='organisations.manage') as manager) priv
        left join private.dashboard_memberships m on m.organisation_id=org.id
        where org.archived_at is null and (priv.manager or m.organisation_id is not null
        or exists(select from private.exchange_scope where staff and jobs))"#,
    ),
    Projection::new(
        "roster_people",
        r#"select p.id,p.display_name,p.active,
        exists(select from public.user_roles where user_id=p.id and role in ('lecturer','senior_lecturer')) as teacher
        from public.profiles p where exists(select from private.roster_scope s where s.manager)
        or exists(select from private.company_lecturers l join private.roster_scope s on s.id=l.organisation_id where l.lecturer_id=p.id)
        or exists(select from private.company_lecturer_blocks b join private.roster_scope s on s.id=b.organisation_id
            where s.client and b.lecturer_id=p.id)
        or exists(select from public.job_claims c join private.reader_job_owners o on o.job_id=c.job_id
            join private.dashboard_memberships m using(organisation_id) where c.lecturer_id=p.id)"#,
    ),
    Projection::new(
        "roster_members",
        r#"select l.organisation_id,l.lecturer_id from private.company_lecturers l
        join private.roster_scope s on s.id=l.organisation_id where s.edition='internal'"#,
    ),
    Projection::new(
        "roster_jobs",
        r#"select j.id,o.organisation_id from public.jobs j join private.reader_job_owners o on o.job_id=j.id
        join private.dashboard_memberships m using(organisation_id)"#,
    ),
    Projection::new(
        "roster_claims",
        r#"select j.organisation_id,c.id,c.lecturer_id,c.job_id,c.status,c.created_at,p.display_name,
        d.decision,d.decided_at,d.rejection_released_at from public.job_claims c join private.roster_jobs j on j.id=c.job_id
        join public.profiles p on p.id=c.lecturer_id left join private.company_lecturer_decisions d on d.claim_id=c.id"#,
    ),
    Projection::new(
        "roster_sessions",
        r#"select a.claim_id,a.starts_at from public.assignment_sessions a
        join private.roster_claims c on c.id=a.claim_id where c.status='confirmed' and a.released_at is null"#,
    ),
    Projection::new(
        "roster_blocks",
        r#"select b.organisation_id,b.lecturer_id,b.version,b.blocked from private.company_lecturer_blocks b
        join private.roster_scope s on s.id=b.organisation_id where s.client or s.manager"#,
    ),
];
pub(super) fn commands(access: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    let defs:&[Definition]=&[
        ("remove","organisation_id,lecturer_id","private.company_lecturers",
            "exists(select from private.roster_scope s where s.id=organisation_id and s.edition='internal' and (s.manager or s.client))",
            "select,delete"),
        ("add","organisation_id,lecturer_id","private.company_lecturers",
            "exists(select from private.roster_scope s where s.id=organisation_id and s.edition='internal' and s.manager)
            and exists(select from private.roster_people p where p.id=lecturer_id and p.active and p.teacher)","insert"),
        ("restriction","organisation_id,lecturer_id,blocked,version","private.company_lecturer_blocks",
            "exists(select from private.roster_scope s where s.id=organisation_id and (s.manager or s.client))",
            "select,insert,update(blocked,version)"),
        ("audit","actor_id,action,resource_id,details","public.audit_events",
            "actor_id=auth.uid() and ((action in ('company.lecturer_added','company.lecturer_removed')
              and exists(select from private.roster_scope s where s.id=resource_id and (s.manager or s.client)))
             or (action in ('company.lecturer_blocked','company.lecturer_unblocked')
              and exists(select from private.roster_blocks b where b.lecturer_id=resource_id and b.organisation_id::text=details->>'organisation_id')))",
            "insert"),
    ];
    access.install(
        "roster_",
        "exists(select from private.roster_scope where client or manager)",
        defs,
    )
}
