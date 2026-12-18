//! Ported from `scripts/participant-cancellation-db-tests.mjs`.
//! Real isolated PostgreSQL checks for self-service whole-course cancellation.

use crate::qa;
use crate::qa::db::{q, with_default_test_database};
use crate::qa::util::random_uuid;

#[tokio::test]
async fn db_participant_cancellation() {
    if !qa::require_portal_test_mode("db_participant_cancellation") {
        return;
    }

    with_default_test_database("participant_cancel", |db| async move {
        let admin = random_uuid();
        let learner = random_uuid();
        let other = random_uuid();
        let template = random_uuid();
        let early = random_uuid();
        let late = random_uuid();
        let unscheduled = random_uuid();
        let organisation = random_uuid();
        let membership_link = random_uuid();
        let manual_room = random_uuid();
        let derived_room = random_uuid();

        let users_sql = [&admin, &learner, &other]
            .iter()
            .map(|id| format!("({},{})", q(id), q(&format!("{id}@example.invalid"))))
            .collect::<Vec<_>>()
            .join(",");

        db.sql(&format!(
            "insert into auth.users(id, email)
               values {users_sql};
    update auth.users
    set email_confirmed_at=now()
    where id = {learner};
    insert into public.user_roles(user_id, role)
    values ({admin}, 'admin'),
           ({learner}, 'participant'),
           ({other}, 'lecturer');
    insert into public.organisations(id, name)
    values ({organisation}, 'Fictional participant course company');
    insert into public.course_templates(id, title)
    values ({template}, 'Fictional course');
    insert into public.course_runs(id, template_id, organisation_id)
    values ({early}, {template}, {organisation}),
           ({late}, {template}, {organisation}),
           ({unscheduled}, {template}, {organisation});
    insert into public.course_sessions(course_run_id, starts_at, ends_at)
    values ({early}, clock_timestamp() + interval '8 days', clock_timestamp() + interval '8 days 1 hour'),
           ({early}, clock_timestamp() + interval '9 days', clock_timestamp() + interval '9 days 1 hour'),
           ({late}, clock_timestamp() + interval '6 days', clock_timestamp() + interval '6 days 1 hour');
    insert into public.course_enrolments(course_run_id, user_id, enrolled_by)
    values ({early}, {learner}, {admin}),
           ({late}, {learner}, {admin}),
           ({unscheduled}, {learner}, {admin});
    insert into private.company_participant_link_requests(id, organisation_id, requested_by, request_id, luminovia_user_id, target_user_id, status, expires_at)
    values ({membership_link}, {organisation}, {admin}, {link_req}, (select luminovia_user_id from public.profiles where id = {learner}), {learner}, 'accepted', now() + interval '14 days');
    insert into private.company_participant_memberships(organisation_id, user_id, status, link_request_id, invited_by, joined_at, version)
    values ({organisation}, {learner}, 'active', {membership_link}, {admin}, now(), 1);
    insert into public.chat_rooms(id, kind, course_run_id, owner_id, title)
    values ({manual_room}, 'participant_course', {early}, {admin}, 'Fictional course room');
    insert into public.chat_members(room_id, user_id)
    values ({manual_room}, {learner});
    insert into private.participant_chat_origins(room_id, user_id, manual)
    values ({manual_room}, {learner}, true);",
            admin = q(&admin),
            learner = q(&learner),
            other = q(&other),
            template = q(&template),
            early = q(&early),
            late = q(&late),
            unscheduled = q(&unscheduled),
            organisation = q(&organisation),
            membership_link = q(&membership_link),
            link_req = q(&random_uuid()),
            manual_room = q(&manual_room),
        ))
        .await?;

        db.actor_with_aal(
            &admin,
            "aal1",
            &format!(
                "select public.set_company_premium({},true,0,{})",
                q(&organisation),
                q(&random_uuid())
            ),
        )
        .await?;

        db.actor(
            &other,
            &format!("select public.cancel_own_course_enrolment({})", q(&early)),
        )
        .await
        .expect_err("expected other lecturer cancellation to fail");
        db.actor(
            &learner,
            &format!("select public.cancel_own_course_enrolment({})", q(&late)),
        )
        .await
        .expect_err("expected late course cancellation to fail");
        db.actor(
            &learner,
            &format!(
                "select public.cancel_own_course_enrolment({})",
                q(&unscheduled)
            ),
        )
        .await
        .expect_err("expected unscheduled course cancellation to fail");

        assert_eq!(
            db.sql(&format!(
                "select status from public.course_enrolments where course_run_id={} and user_id={}",
                q(&late),
                q(&learner)
            ))
            .await?,
            "enrolled"
        );

        db.actor(
            &learner,
            &format!("select public.cancel_own_course_enrolment({})", q(&early)),
        )
        .await?;

        assert_eq!(
            db.sql(&format!(
                "select status from public.course_enrolments where course_run_id={} and user_id={}",
                q(&early),
                q(&learner)
            ))
            .await?,
            "removed"
        );
        assert_eq!(
            db.sql(&format!(
                "select count(*) from public.course_sessions where course_run_id={}",
                q(&early)
            ))
            .await?,
            "2"
        );
        assert_eq!(
            db.sql(&format!(
                "select count(*) from public.chat_members where room_id={} and user_id={} and removed_at is null",
                q(&manual_room),
                q(&learner)
            ))
            .await?,
            "1"
        );
        assert_eq!(
            db.sql(&format!(
                "select count(*) from public.audit_events where resource_id={} and actor_id={} and details->>'self_cancelled'='true'",
                q(&early),
                q(&learner)
            ))
            .await?,
            "1"
        );

        db.actor(
            &learner,
            &format!("select public.cancel_own_course_enrolment({})", q(&early)),
        )
        .await
        .expect_err("expected duplicate cancellation to fail");

        // Exercise both sides of the seven-day boundary without relying on a stale UI clock.
        let just_open = random_uuid();
        let just_closed = random_uuid();
        db.sql(&format!(
            "insert into public.course_runs(id, template_id, organisation_id)
               values ({just_open}, {template}, {organisation}),
                      ({just_closed}, {template}, {organisation});
   insert into public.course_sessions(course_run_id,starts_at,ends_at) values
    ({just_open},clock_timestamp()+interval '7 days 10 seconds',clock_timestamp()+interval '7 days 1 hour'),
    ({just_closed},clock_timestamp()+interval '6 days 23 hours 59 minutes 59 seconds',clock_timestamp()+interval '7 days 1 hour');
   insert into public.course_enrolments(course_run_id,user_id,enrolled_by) values({just_open},{learner},{admin}),({just_closed},{learner},{admin});",
            just_open = q(&just_open),
            just_closed = q(&just_closed),
            template = q(&template),
            organisation = q(&organisation),
            learner = q(&learner),
            admin = q(&admin),
        ))
        .await?;

        db.actor(
            &learner,
            &format!(
                "select public.cancel_own_course_enrolment({})",
                q(&just_closed)
            ),
        )
        .await
        .expect_err("expected just_closed cancellation to fail");
        db.actor(
            &learner,
            &format!(
                "select public.cancel_own_course_enrolment({})",
                q(&just_open)
            ),
        )
        .await?;

        let derived_run = random_uuid();
        db.sql(&format!(
            "insert into public.course_runs(id,template_id,organisation_id) values({derived_run},{template},{organisation});
   insert into public.course_sessions(course_run_id,starts_at,ends_at) values({derived_run},now()+interval '8 days',now()+interval '8 days 1 hour');
   insert into public.course_enrolments(course_run_id,user_id,enrolled_by) values({derived_run},{learner},{admin});
   insert into public.chat_rooms(id,kind,course_run_id,owner_id,title) values({derived_room},'participant_course',{derived_run},{admin},'Fictional derived room');
   insert into public.chat_members(room_id,user_id) values({derived_room},{learner});
   insert into private.participant_chat_origins(room_id,user_id,assignment) values({derived_room},{learner},true);",
            derived_run = q(&derived_run),
            template = q(&template),
            organisation = q(&organisation),
            learner = q(&learner),
            admin = q(&admin),
            derived_room = q(&derived_room),
        ))
        .await?;

        db.actor(
            &learner,
            &format!(
                "select public.cancel_own_course_enrolment({})",
                q(&derived_run)
            ),
        )
        .await?;

        assert_eq!(
            db.sql(&format!(
                "select count(*) from public.chat_members where room_id={} and user_id={} and removed_at is not null",
                q(&derived_room),
                q(&learner)
            ))
            .await?,
            "1"
        );

        println!(
            "PASS participant course cancellation: ownership, deadline, unscheduled, complete block, audit and chat origins"
        );
        Ok(())
    })
    .await
    .expect("db_participant_cancellation failed");
}
