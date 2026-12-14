//! Shared contact fields are individually opt-in. The recipient projection
//! deliberately never carries a rating author's identity.
use super::{Projection, commands::Commands};

pub(super) const PROJECTIONS: &[Projection] = &[
    Projection::new(
        "people_staff",
        r#"select p.id,p.luminovia_user_id,p.display_name,p.bio_de,p.bio_en,p.time_zone,
 d.country,d.languages,d.labels from private.profile_people a join public.profiles p on p.id=a.id and p.active
 left join public.profile_details d on d.user_id=p.id
 where (select operational from private.reader_identity)
 and current_setting('request.path',true) in ('/rpc/people_directory','/rpc/person_contact')
 and exists(select from public.user_roles u where u.user_id=p.id and u.role in ('lecturer','senior_lecturer','admin','owner','management'))"#,
    ),
    Projection::new(
        "people_contacts",
        r#"select s.id,
 case when v.email_visible then u.email end as email,case when v.phone_visible then p.phone end as phone
 from private.people_staff s join public.profiles p using(id) join auth.users u using(id)
 join private.staff_contact_visibility v on v.user_id=s.id
 where current_setting('request.path',true)='/rpc/person_contact'
 and s.id=nullif(current_setting('luminovia.people_user',true),'')::uuid
 and exists(select from private.reader_roles where role in ('lecturer','senior_lecturer','admin','owner','management'))"#,
    ),
    Projection::new(
        "people_topics",
        r#"select s.id user_id,t.id,t.label_de,t.label_en,t.kind,l.verified,l.valid_until
 from private.people_staff s join public.lecturer_topics l on l.user_id=s.id join public.topics t on t.id=l.topic_id
 left join private.staff_contact_visibility v on v.user_id=s.id
 where current_setting('request.path',true)='/rpc/people_directory' and (s.id=auth.uid() or
 case when exists(select from private.reader_roles where role='client')
 then exists(select from private.dashboard_memberships) and coalesce(v.topics_visible,true)
 else exists(select from private.reader_grants where permission='qualifications.verify') end)"#,
    ),
    Projection::new(
        "people_scores",
        r#"select lecturer_id,rating from private.profile_reviews
 where current_setting('request.path',true)='/rpc/people_directory'
 and premium and (own_profile or case when client then member else staff or participant end)
 and status='completed' and not hidden and deleted_at is null"#,
    ),
    Projection::new(
        "people_rating_actor",
        r#"select i.id,i.operational,i.participant,
 nullif(current_setting('luminovia.people_user',true),'')::uuid as target
 from private.reader_identity i where (i.operational or i.participant)
 and (select edition='internal' from private.reader_installation)
 and current_setting('request.path',true) in ('/rpc/person_rating','/rpc/save_person_rating')"#,
    ),
    Projection::new(
        "people_rateable",
        r#"select p.id from private.people_rating_actor a
 join public.profiles p on p.id=a.target and p.active and p.id<>a.id
 where (a.operational and (
 exists(select from private.profile_people x where x.id=p.id)
 or case when exists(select from private.reader_roles where role='client')
 then not exists(select from public.user_roles where user_id=p.id and role='client')
 and exists(select from private.reader_chat_history h where h.client_id=a.id and h.lecturer_id=p.id)
 when exists(select from public.user_roles where user_id=p.id and role='client')
 then exists(select from private.reader_chat_history h where h.client_id=p.id and h.lecturer_id=a.id)
 else exists(select from private.reader_chat_peers m join private.reader_chat_peers n using(room_id)
 where m.user_id=a.id and n.user_id=p.id) end))
 or exists(select from private.reader_chat_peers n join public.chat_rooms r on r.id=n.room_id
 join public.chat_members m on m.room_id=r.id and m.user_id=a.id and m.removed_at is null
 where n.user_id=p.id and ((a.operational and exists(select from private.reader_task_rooms t where t.id=r.id))
 or (a.participant and exists(select from private.reader_chat_peers own where own.user_id=a.id and own.room_id=r.id))))"#,
    ),
    Projection::new(
        "people_received",
        r#"select r.id,r.stars,r.comment,r.updated_at from private.person_ratings r
 join private.people_rating_actor a on a.id=r.person_id and a.target=a.id
 where current_setting('request.path',true)='/rpc/person_rating' order by r.updated_at desc,r.id desc limit 30"#,
    ),
    Projection::new(
        "people_authored",
        r#"select r.stars,r.comment from private.person_ratings r
 join private.people_rateable p on p.id=r.person_id where r.author_id=auth.uid()"#,
    ),
    Projection::new(
        "people_company",
        r#"select c.id from private.learning_clients c
 where current_setting('request.path',true)='/rpc/course_instructor_rating_overview'
 and c.id=nullif(current_setting('luminovia.people_company',true),'')::uuid
 and not exists(select from private.deletion_operations d where d.kind='organisation' and d.target_id=c.id)"#,
    ),
    Projection::new(
        "people_instructor_scores",
        r#"select a.id,a.display_name,e.score from (
 select distinct t.run_id,t.id,t.display_name from private.people_company c
 join private.evaluation_courses r on r.organisation_id=c.id and (r.manager or r.client)
 join private.evaluation_lecturers t on t.run_id=r.id
 where exists(select from public.course_sessions s where s.course_run_id=r.id and s.ends_at is not null)
 and not exists(select from public.course_sessions s where s.course_run_id=r.id and s.ends_at>=statement_timestamp())
 ) a left join private.course_evaluations e on e.run_id=a.run_id and e.subject_id=a.id
 and e.subject_kind='lecturer' and e.rater_role in ('learner','company')"#,
    ),
];
pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    c.install(
        "people_write_",
        "current_setting('request.path',true)='/rpc/save_person_rating'",
        &[(
            "ratings",
            "author_id,person_id,stars,comment,updated_at",
            "private.person_ratings",
            "author_id=auth.uid() and person_id in(select id from private.people_rateable)",
            "select,insert(author_id,person_id,stars,comment),update(stars,comment,updated_at)",
        )],
    )
}
