use std::io::{self, Write};
pub(super) fn views(out: &mut impl Write) -> io::Result<()> {
    for (name, rows) in [
        (
            "message",
            r#"select e.id,e.notification_id,e.occurrence_at,e.academy_release_commit,e.assignment_change_state,
 null::uuid subscription_id from private.relay_scope s join private.notification_email_outbox e on e.id=s.target and e.lease_token=s.token
 where e.lease_until>now() and ((s.operation='prepare_email' and e.state='leased')
 or (s.operation='authorize_email' and not s.internal and e.state='sending' and e.academy_authorized_at is null))
 union all select p.id,p.notification_id,p.occurrence_at,null,null,p.subscription_id
 from private.relay_scope s join private.notification_push_outbox p on p.id=s.target and p.lease_token=s.token
 where p.lease_until>now() and s.internal and s.operation='prepare_push' and p.state='leased'"#,
        ),
        // Preserve deployed column order. Old workers must not mistake a
        // future contract for a current one when only reading contract_end.
        // The receiving Rust worker checks both dates against one clock.
        (
            "recipient",
            r#"select n.id,n.user_id,n.resource_id,n.kind,p.locale,u.email,box.assignment_change_state,
 d.time_zone,d.quiet_start,d.quiet_end,d.email_enabled,d.version,
 f.user_id is not null has_preferences,f.delivery_channels,f.chat,f.events,f.invoices,f.reminders,f.forum,f.job_updates,
 box.academy_release_commit,scope.release_commit,scope.licence,
 exists(select from public.user_roles where user_id=n.user_id and role in('owner','admin','management','lecturer','senior_lecturer','client')) operational,
 exists(select from public.user_roles where user_id=n.user_id and role='participant')
 and not exists(select from public.user_roles where user_id=n.user_id and role<>'participant') participant,
 exists(select from public.invoices where id=n.resource_id and user_id=n.user_id) owner_invoice,
 false upcoming,false expiring,
 exists(select from public.messages m join public.chat_members cm on cm.room_id=m.room_id and cm.user_id=n.user_id where m.id=n.resource_id and m.deleted_at is null and cm.removed_at is null and not cm.muted) unmuted,
 false available,
 exists(select from private.course_offer_mail_publications where job_id=n.resource_id) mail_duplicate,
 exists(select from public.notifications pub join private.notification_push_outbox delivery on delivery.notification_id=pub.id
 where pub.user_id=n.user_id and pub.kind='course_offer_published' and pub.resource_id=n.resource_id and delivery.subscription_id=box.subscription_id) push_duplicate,
 null::text contract_end,
 (select a.starts_at from public.assignment_sessions a join public.job_claims c on c.id=a.claim_id
 where n.kind='session_reminder' and a.id=n.resource_id and c.lecturer_id=n.user_id and c.status='confirmed'
 and a.released_at is null) reminder_start,
 offer.id is not null published_offer,offer.claim_deadline offer_deadline,
 agreement.effective_from::text contract_start_at,agreement.expires_at::text contract_expires_at,
 array(select r.role::text from public.user_roles r where scope.internal and r.user_id=n.user_id) recipient_roles
 from private.relay_message box join public.notifications n on n.id=box.notification_id and n.created_at=box.occurrence_at
 left join public.contracts agreement on n.kind='contract_expiring'
 and agreement.id=n.resource_id and agreement.user_id=n.user_id
 and agreement.status='active' and agreement.revoked_at is null
 left join public.jobs offer on n.kind in ('job_matching','job_reopened') and offer.id=n.resource_id and offer.status='published'
 join public.profiles p on p.id=n.user_id and p.active
 left join auth.users u on u.id=p.id and u.email_confirmed_at is not null
 left join private.delivery_preferences d on d.user_id=p.id
 left join private.notification_preferences f on f.user_id=p.id cross join private.relay_scope scope"#,
        ),
        (
            "device",
            r#"select s.device_token,s.endpoint,s.p256dh,s.auth_secret
 from private.relay_message m join private.notification_push_outbox b on b.id=m.id
 join private.push_subscriptions s on s.id=b.subscription_id and s.active and s.consent_generation=b.subscription_generation
 join public.notifications n on n.id=m.notification_id and n.user_id=s.user_id
 where (s.expires_at is null or s.expires_at>now()) and exists(select from private.push_configuration where enabled)"#,
        ),
        (
            "heading",
            r#"select j.title,null::uuid job_id from private.relay_recipient n join private.assignment_change_requests x on x.id=n.resource_id
 join public.job_claims c on c.id=x.claim_id join public.jobs j on j.id=c.job_id where n.kind='assignment_change' and n.assignment_change_state is not null
 union all select t.title,null from private.relay_recipient n join public.course_runs r on r.id=n.resource_id and r.archived_at is null
 join public.course_templates t on t.id=r.template_id join public.course_enrolments e on e.course_run_id=r.id and e.user_id=n.user_id and e.status='enrolled'
 where n.kind in ('academy_course_enrolled','course_schedule_changed')
 union all select j.title,j.id from private.relay_recipient n join public.job_claims c on c.lecturer_id=n.user_id join public.jobs j on j.id=c.job_id
 where (n.kind in ('claim_confirmed','claim_cancelled') and c.id=n.resource_id)
 or (n.kind='session_reminder' and exists(select from public.assignment_sessions a where a.id=n.resource_id and a.claim_id=c.id))
 union all select j.title,j.id from private.relay_recipient n join public.jobs j on j.id=n.resource_id where n.kind in('job_matching','job_reopened')"#,
        ),
    ] {
        writeln!(
            out,
            "create or replace view private.relay_{name} with (security_barrier=true) as {rows};
 revoke all on private.relay_{name} from public,anon,authenticated,service_role;
 grant select on private.relay_{name} to service_role;"
        )?;
    }
    Ok(())
}
