/** Verify email and push preparation on fictional accounts without external delivery. */
import assert from "node:assert/strict";
import {createECDH, randomBytes, randomUUID} from "node:crypto";
import {quoteSql as q, withTestDatabase} from "./testing/database.mjs";
import {assertLmsResponse} from "./testing/premium-lms-contract.mjs";

const key = () => {
    const ecdh = createECDH("prime256v1");
    ecdh.generateKeys();
    return ecdh.getPublicKey().toString("base64url");
};
await withTestDatabase("web_push_test", async ({sql, actor}) => {
    const owner = randomUUID(),
        peer = randomUUID(),
        admin = randomUUID();
    await sql(
        `insert into auth.users(id, email)
         values (${q(owner)}, 'push-owner@example.invalid'),
                (${q(peer)}, 'push-peer@example.invalid'),
                (${q(admin)}, 'push-admin@example.invalid');
        insert into public.user_roles(user_id, role)
        values (${q(owner)}, 'lecturer'),
               (${q(peer)}, 'lecturer'),
               (${q(admin)}, 'admin')`,
    );
    const service = (name, args = "") =>
        sql(
            `begin;set local role service_role;select coalesce(to_jsonb(public.${name}(${args})),'null'::jsonb);commit;`,
        ).then(JSON.parse);
    const own = async (id, name, args = "") => {
        const result = JSON.parse(await actor(id,
            `select coalesce(to_jsonb(public.${name}(${args})),'null'::jsonb)`,
        ));
        assertLmsResponse(name, result);
        return result;
    };
    const subscription = {
        endpoint: "https://fcm.googleapis.com/fcm/send/fictional-provider-token",
        keys: {p256dh: key(), auth: randomBytes(16).toString("base64url")},
    };
    const register = (id = owner, sub = subscription) =>
        own(
            id,
            "register_push_device",
            `${q(JSON.stringify(sub))}::jsonb,${q(randomUUID())},'Fictional device'`,
        );
    assert.deepEqual(await own(owner, "my_push_devices"), {
        enabled: false,
        public_key: null,
        devices: [],
    });
    await assert.rejects(register(), /55000/);
    await service("configure_web_push", `${q(key())},true`);
    await assert.rejects(
        actor(owner, `select public.configure_web_push(${q(key())},true)`),
        /permission denied/,
    );
    for (const endpoint of [
        "http://127.0.0.1/private",
        "https://fcm.googleapis.com.evil.invalid/token",
        "https://user:pass@fcm.googleapis.com/token",
        "https://fcm.googleapis.com:8443/token",
        "https://fcm.googleapis.com/token?secret=x",
    ]) {
        await assert.rejects(
            register(owner, {...subscription, endpoint}),
            /22023/,
        );
    }
    const id = await register();
    assert.equal((await own(owner, "my_push_devices")).devices.length, 1);
    await assert.rejects(register(peer), /42501/);
    assert.deepEqual((await own(admin, "my_push_devices")).devices, []);
    assert.equal(await own(peer, "remove_push_device", q(id)), false);
    await assert.rejects(
        actor(admin, "select * from private.push_subscriptions"),
        /permission denied/,
    );
    await assert.rejects(
        actor(owner, "select public.lease_notification_push(1)"),
        /permission denied/,
    );
    const notice = randomUUID();
    await sql(`update public.profiles set locale='en' where id=${q(owner)}`);
    await sql(
        `begin;insert into public.notifications(id,user_id,kind,resource_id) values(${q(notice)},${q(owner)},'claim_cancelled',${q(randomUUID())});rollback`,
    );
    assert.deepEqual(await service("lease_notification_push"), []);
    await sql(
        `insert into public.notifications(id, user_id, kind, resource_id)
         values (${q(notice)}, ${q(owner)}, 'claim_cancelled', ${q(randomUUID())})`,
    );
    const leases = await Promise.all(
        Array.from({length: 50}, () => service("lease_notification_push", "1")),
    );
    assert.equal(leases.flat().length, 1);
    const lease = leases.flat()[0];
    assert.equal(
        await service(
            "prepare_notification_push",
            `${q(lease.id)},${q(randomUUID())}`,
        ),
        null,
    );
    const row = await service(
        "prepare_notification_push",
        `${q(lease.id)},${q(lease.lease_token)}`,
    );
    assert.equal(row.subscription.endpoint, subscription.endpoint);
    assert.equal(row.locale, "en");
    assert.equal("title" in row, false);
    assert.equal("body" in row, false);
    assert.equal(
        await service(
            "finish_notification_push",
            `${q(lease.id)},${q(lease.lease_token)},'accepted'`,
        ),
        true,
    );
    assert.equal(
        await service(
            "finish_notification_push",
            `${q(lease.id)},${q(lease.lease_token)},'accepted'`,
        ),
        true,
    );
    assert.equal(
        await service(
            "finish_notification_push",
            `${q(lease.id)},${q(lease.lease_token)},'retry'`,
        ),
        false,
    );
    const second = randomUUID();
    await sql(
        `insert into public.notifications(user_id, kind, resource_id)
         values (${q(owner)}, 'claim_cancelled', ${q(second)})`,
    );
    const gone = (await service("lease_notification_push"))[0];
    await service(
        "prepare_notification_push",
        `${q(gone.id)},${q(gone.lease_token)}`,
    );
    assert.equal(
        await service(
            "finish_notification_push",
            `${q(gone.id)},${q(gone.lease_token)},'gone','subscription_gone'`,
        ),
        true,
    );
    assert.deepEqual((await own(owner, "my_push_devices")).devices, []);
    await register();
    await sql(
        `insert into public.notifications(user_id, kind, resource_id)
         values (${q(owner)}, 'claim_cancelled', ${q(randomUUID())})`,
    );
    const revoked = (await service("lease_notification_push"))[0];
    await own(owner, "remove_push_device", q(id));
    assert.equal(
        await service(
            "prepare_notification_push",
            `${q(revoked.id)},${q(revoked.lease_token)}`,
        ),
        null,
    );
    // A verified, previously opted-in account can keep an active device after
    // demotion. Neither worker may prepare its already committed receipt.
    await register();
    const retiredNotice = randomUUID();
    await sql(`
      update auth.users set email_confirmed_at=now() where id=${q(owner)};
      update private.delivery_preferences set email_enabled=true,version=2 where user_id=${q(owner)};
      insert into public.notifications(id,user_id,kind,resource_id)
        values (${q(retiredNotice)}, ${q(owner)}, 'claim_cancelled', ${q(randomUUID())});
    `);
    const [guestPush] = await service("lease_notification_push", "1");
    const [guestMail] = await service("lease_notification_emails", "1");
    assert.ok(guestPush && guestMail);
    await sql(`update public.user_roles set role='guest' where user_id=${q(owner)}`);
    assert.equal(
        await service("prepare_notification_push", `${q(guestPush.id)},${q(guestPush.lease_token)}`),
        null,
    );
    assert.equal(
        await service("prepare_notification_email", `${q(guestMail.id)},${q(guestMail.lease_token)}`),
        null,
    );
    for (const channel of ["push", "email"]) {
        assert.equal(await sql(`select state from private.notification_${channel}_outbox
          where notification_id=${q(retiredNotice)}`), "suppressed");
    }
    await sql(`update public.user_roles set role='lecturer' where user_id=${q(owner)};
        delete from private.notification_push_outbox; delete from private.notification_email_outbox`);
    const renewed = randomUUID();
    await sql(`insert into public.notifications(id,user_id,kind,resource_id)
        values(${q(renewed)},${q(owner)},'claim_confirmed',${q(randomUUID())})`);
    const channels = [
        {kind: "email", lease: "lease_notification_emails"},
        {kind: "push", lease: "lease_notification_push"},
    ];
    const previous = await Promise.all(channels.map(({lease}) => service(lease, "1")));
    await sql(`update public.notifications set created_at=created_at+interval '1 second' where id=${q(renewed)}`);
    for (const [index, {kind, lease}] of channels.entries()) {
        const table = `private.notification_${kind}_outbox`;
        const [old] = previous[index];
        const prepare = (row) => service(`prepare_notification_${kind}`, `${q(row.id)},${q(row.lease_token)}`);
        assert.equal(await prepare(old), null);
        assert.equal(await sql(`select state from ${table} where id=${q(old.id)}`), "suppressed");
        let [current] = await service(lease, "1");
        for (let retry = 0; retry < 6; retry++) {
            await sql(`update ${table} set lease_until=now()-interval '1 second' where id=${q(current.id)}`);
            const [recovered] = await service(lease, "1");
            assert.equal(recovered.id, current.id);
            assert.notEqual(recovered.lease_token, current.lease_token);
            current = recovered;
        }
        assert.equal(await sql(`select attempts from ${table} where id=${q(current.id)}`), "1");
        assert.ok(await prepare(current));
        await sql(`update ${table} set lease_until=now()-interval '1 second' where id=${q(current.id)}`);
        assert.deepEqual(await service(lease, "1"), []);
        assert.equal(await sql(`select state from ${table} where id=${q(current.id)}`), "uncertain");
    }
    console.log("PASS both channels suppress replaced occurrences, reuse unprepared leases and fence stale sends");
    const queuePush = async () => {
        await sql(`insert into public.notifications(user_id,kind,resource_id)
            values(${q(owner)},'claim_confirmed',${q(randomUUID())})`);
        const [leased] = await service("lease_notification_push", "1");
        return leased;
    };
    const liveBinding = (await own(owner, "my_push_devices")).devices[0];
    const renewConsent = async () => {
        assert.equal(await own(owner, "remove_push_device", q(id)), true);
        assert.equal(await own(owner, "register_push_device",
            `${q(JSON.stringify(subscription))},${q(liveBinding.device_token)},'Fictional device'`), id);
    };
    const preparedPush = row => service("prepare_notification_push", `${q(row.id)},${q(row.lease_token)}`);
    const fromOldConsent = await queuePush();
    await renewConsent();
    assert.equal(await preparedPush(fromOldConsent), null);
    const sending = await queuePush();
    assert.equal((await preparedPush(sending)).device_token, liveBinding.device_token);
    await renewConsent();
    assert.equal(await service("finish_notification_push", `${q(sending.id)},${q(sending.lease_token)},'gone'`), true);
    assert.equal((await own(owner, "my_push_devices")).devices.length, 1);
    console.log("PASS queued and in-flight push work stays bound to its original device consent");
    await register(peer, {
        ...subscription, endpoint: "https://fcm.googleapis.com/fcm/send/fictional-peer-token",
    });
    const [alreadyScanned, neverScanned] = [owner, peer].sort();
    await sql(`insert into private.notification_preferences(user_id,reminders)
        values(${q(owner)},true),(${q(peer)},true)
        on conflict(user_id) do update set reminders=true;
        update private.push_subscriptions set last_reminder_scan_at =
          case when user_id=${q(neverScanned)} then null else now()-interval '16 minutes' end
        where user_id in (${q(owner)},${q(peer)})`);
    await service("refresh_push_reminders", "1");
    assert.equal(await sql(`select user_id from private.push_subscriptions
        where last_reminder_scan_at>now()-interval '1 minute'`), neverScanned);
    await service("refresh_push_reminders", "1");
    assert.equal(await sql(`select user_id from private.push_subscriptions
        where user_id=${q(alreadyScanned)} and last_reminder_scan_at>now()-interval '1 minute'`), alreadyScanned);
    console.log("PASS a bounded push refresh prioritizes the least recently seen eligible recipient");
    console.log(
        "PASS push defaults/identity/configuration, endpoints/key validation, foreign/admin isolation, rollback,50worker race, minimal payload, fencing/idempotency,410revocation and queued opt-out",
    );
    console.log("PASS queued email and push receipts honor the recipient's current operational role");
});
