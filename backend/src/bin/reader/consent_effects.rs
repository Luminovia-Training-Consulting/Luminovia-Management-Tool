use std::io::{self, Write};

// Preserve the previous worker's exact fingerprint during rolling updates.
const PRIOR_ROTATION: &str = "549e014ef43296f25517a09afc982e7c69eea382be6bf01a7311fff01256e159";
const PRIOR_RELAY_DISABLE: &str =
    "ea902866f86d3c5f5a37c1544327ff3c5a4bf866e93868586a6667cc13cd2b93";

pub(super) fn install(out: &mut impl Write, login: &str) -> io::Result<()> {
    // CASE avoids executing unrelated branches, but PostgreSQL still plans
    // every expanded security-barrier graph. Isolate each writer at plan time.
    for (origin, predicate) in [
        (
            "native",
            "exists(select from private.native_notice_rows x where x.id=n.id)",
        ),
        (
            "reminders",
            "current_setting('request.path',true)='/rpc/refresh_my_notifications' and exists(select from private.channel_write_reminders x where x.id=n.id)",
        ),
        (
            "orders",
            "exists(select from private.order_records x where x.notification_id=n.id) or (n.kind='customer_order_lecturer_confirmed' and exists(select from private.order_notices x where x.id=n.id))",
        ),
        (
            "publication",
            "exists(select from private.offer_mail_fresh x where x.id=n.id)",
        ),
    ] {
        writeln!(
            out,
            r#"create or replace view private.enqueue_choices_{origin} with (security_barrier=true) as
 select n.id,n.kind,
   p.delivery_channels #> array['email',current_setting('luminovia.channel_category',true)] email_choice,
   p.delivery_channels #> array['push',current_setting('luminovia.channel_category',true)] push_choice
 from public.notifications n
 left join private.notification_preferences p on p.user_id=n.user_id
   and exists(select from private.installation_identity where singleton and edition='internal')
 where session_user='{login}'::name and current_user='authenticated' and current_setting('request.method',true)='POST'
 and n.id=any(string_to_array(nullif(current_setting('luminovia.channel_targets',true),''),',')::uuid[])
 and current_setting('luminovia.channel_origin',true)='{origin}' and {predicate};
revoke all on private.enqueue_choices_{origin} from public, anon, service_role, authenticated;
grant select on private.enqueue_choices_{origin} to authenticated;"#
        )?;
    }
    // The previous API may still be serving requests during a rolling update.
    writeln!(
        out,
        r#"create or replace view private.enqueue_choices with (security_barrier=true) as
 select * from private.enqueue_choices_native
 union all select * from private.enqueue_choices_reminders
 union all select * from private.enqueue_choices_orders
 union all select * from private.enqueue_choices_publication;
 revoke all on private.enqueue_choices from public,anon,authenticated,service_role;
 grant select on private.enqueue_choices to authenticated;
 select pg_get_userbyid(relowner) as licence_table_owner from pg_class
 where oid='private.installation_verified_licence'::regclass \gset"#
    )?;
    let writer = format!(
        "session_user='{login}'::name and current_user='authenticated' and current_setting('request.method',true)='POST'"
    );
    let rotation = super::participant_hooks::worker_fingerprint(
        &[PRIOR_ROTATION],
        &[luminovia_backend::invoice_repository::worker_receipts_dao::rotation_signature()],
    );
    use luminovia_backend::invoice_repository::mail_worker::{RelayChannel, disable_signature};
    let relay = super::participant_hooks::rolling_fingerprint(
        &[disable_signature()],
        &[PRIOR_RELAY_DISABLE],
    );
    use super::notification_create::ReminderWrite;
    let email = ReminderWrite::Deliver(RelayChannel::Email).gate();
    let push = ReminderWrite::Deliver(RelayChannel::Push).gate();
    let epoch = "((old.version IS DISTINCT FROM new.version) OR ((old.enabled AND old.activation) IS DISTINCT FROM (new.enabled AND new.activation)))";
    let downgrade = r#"(((old.terms -> 'modules'::text) = '["lms"]'::jsonb) AND ((new.terms -> 'modules'::text) = '["lms-standard"]'::jsonb))"#;
    for (name,event,table,func,args,predicate,skip) in [
        ("advance_push_device_consent","BEFORE UPDATE OF active, device_token, p256dh, auth_secret, expires_at",
         "private.push_subscriptions","advance_push_device_consent","","",
         format!("(({writer} and new.user_id=auth.uid() and old.id=new.id and new.id::text=current_setting('luminovia.push_generation',true)
           and current_setting('request.path',true) in ('/rpc/register_push_device','/rpc/remove_push_device'))
           or (session_user='luminovia_push_operator'::name and current_user=session_user
               and inet_server_addr() is null and {rotation} and new.id=old.id and old.active and not new.active)
           or (case when current_user='service_role'::name and current_setting('role',true)='service_role' then
           obj_description(to_regclass('private.relay_subscriptions'),'pg_class') collate \"C\"='Luminovia Rust push relay v1 '||session_user::text
           and {relay} and old.id=new.id and old.active and not new.active
           and current_setting('luminovia.relay_operation',true)='finish_push'
           and new.consent_generation::text=current_setting('luminovia.relay_advance',true)
           else false end))")),
        ("advance_company_webhook_access_epoch","BEFORE UPDATE OF enabled, activation, version",
         "private.company_premium_settings","advance_company_webhook_access_epoch","",epoch,
         format!("{writer} and new.organisation_id=old.organisation_id and new.organisation_id::text=current_setting('luminovia.access_epoch',true)
           and current_setting('request.path',true) in ('/rpc/set_company_lms_activation','/rpc/set_company_premium','/rpc/save_organisation',
           '/rpc/course_catalogue_json_apply','/rpc/platform_json_plan')")),
        ("notification_email_channel_preference","BEFORE INSERT","private.notification_email_outbox",
         "check_notification_channel_enqueue","'email'","",format!("({email} or ({writer} and new.notification_id::text=any(string_to_array(current_setting('luminovia.approved_email',true),','))))")),
        ("notification_push_channel_preference","BEFORE INSERT","private.notification_push_outbox",
         "check_notification_channel_enqueue","'push'","",format!("({push} or ({writer} and new.notification_id::text=any(string_to_array(current_setting('luminovia.approved_push',true),','))))")),
        ("cancel_downgraded_academy_webhooks","AFTER UPDATE OF terms","private.installation_verified_licence",
         "cancel_downgraded_academy_webhooks","",downgrade,
         "current_user=session_user and session_user=:'licence_table_owner'::name and inet_server_addr() is null
          and current_setting('application_name',true)='luminovia-academy' and old.installation_id=new.installation_id
          and old.installation_id::text=current_setting('luminovia.academy_downgrade',true)
          and old.terms->>'release_commit'=current_setting('luminovia.academy_previous_release',true)".to_owned())
    ] {
        let shape=format!("CREATE TRIGGER {name} {event} ON {table} FOR EACH ROW");
        let (original,retain)=if predicate.is_empty(){(String::new(),String::new())}else{
            (format!(" WHEN ({predicate})"),format!("{predicate} and "))
        };
        let legacy=if name=="advance_push_device_consent"{"or obj_description(t.oid,'pg_trigger')='Luminovia Rust channel split v1'"}else{""};
        writeln!(out,r#"select (case when exists(select from pg_trigger t where t.tgrelid='{table}'::regclass
 and t.tgname='{name}' and not t.tgisinternal and t.tgenabled='O'
 and t.tgfoid=to_regprocedure('private.{func}()')
 and (pg_get_triggerdef(t.oid)=$expected${shape}{original} EXECUTE FUNCTION private.{func}({args})$expected$
 or ((obj_description(t.oid,'pg_trigger')='Luminovia Rust consent effects v1' {legacy})
 and starts_with(pg_get_triggerdef(t.oid),$start${shape} WHEN $start$))))
 then '{login}' else '' end)::regrole;
create or replace trigger {name} {event} on {table} for each row
 when ({retain}not coalesce(pg_trigger_depth()=0 and {skip},false))
 execute function private.{func}({args});
comment on trigger {name} on {table} is 'Luminovia Rust consent effects v1';"#)?;
    }
    Ok(())
}

#[test]
fn choices_only_expand_the_authorized_event_source() {
    let mut buffer = Vec::new();
    install(&mut buffer, "fixture_login").unwrap();
    let sql = String::from_utf8(buffer).unwrap();
    for (origin, table) in [
        ("native", "native_notice_rows"),
        ("reminders", "channel_write_reminders"),
        ("orders", "order_records"),
        ("publication", "offer_mail_fresh"),
    ] {
        let view = format!("private.enqueue_choices_{origin}");
        let body = sql
            .split_once(&format!("create or replace view {view} "))
            .unwrap()
            .1
            .split_once(';')
            .unwrap()
            .0;
        assert!(body.contains(&format!(
            "current_setting('luminovia.channel_origin',true)='{origin}'"
        )));
        assert!(body.contains(&format!("from private.{table} x")));
        for gate in [
            "security_barrier=true",
            "session_user='fixture_login'",
            "current_user='authenticated'",
            "request.method",
            "channel_targets",
            "channel_category",
        ] {
            assert!(body.contains(gate), "missing {gate}");
        }
        assert_eq!(
            body.matches(" x where x.").count(),
            if origin == "orders" { 2 } else { 1 }
        );
        if origin == "orders" {
            assert!(body.contains("from private.order_notices x"));
            assert!(body.contains("customer_order_lecturer_confirmed"));
        }
        assert_eq!(
            body.contains("/rpc/refresh_my_notifications"),
            origin == "reminders"
        );
        assert!(sql.contains(&format!("grant select on {view} to authenticated;")));
    }
}

#[test]
fn relay_gate_retains_only_the_prior_and_bound_disable_commands() {
    use luminovia_backend::invoice_repository::mail_worker::disable_signature;
    let mut buffer = Vec::new();
    install(&mut buffer, "fixture_login").unwrap();
    let ddl = String::from_utf8(buffer).unwrap();
    let gate = super::participant_hooks::rolling_fingerprint(
        &[disable_signature()],
        &[PRIOR_RELAY_DISABLE],
    );
    assert_eq!(ddl.matches(&gate).count(), 1);
    assert_eq!(ddl.matches(PRIOR_ROTATION).count(), 1);
    assert_eq!(ddl.matches(PRIOR_RELAY_DISABLE).count(), 1);
    assert!(!ddl.contains(disable_signature()));
    assert!(ddl.contains("current_setting('luminovia.relay_operation',true)='finish_push'"));
    assert!(
        ddl.contains(
            "new.consent_generation::text=current_setting('luminovia.relay_advance',true)"
        )
    );
}
