/** Actual native Auth/password-only authentication/REST audit reader; canonical disposable stack only. */
import assert from "node:assert/strict";
import {randomUUID} from "node:crypto";
import {createClient} from "@supabase/supabase-js";
import {withApiFixture} from "./testing/api.mjs";
import {rpcResponse} from "./testing/openapi-contract.mjs";

const auditPage = rpcResponse("admin_audit_events");
const clearedActivity = rpcResponse("clear_administration_activity");

await withApiFixture(
    async ({actor, passwordOnly, service, checked, suffix, url}) => {
        const administrator = await actor("audit-admin", "admin"),
            peerAdmin = await actor("audit-peer-admin", "admin"),
            manager = await actor("audit-management", "management"),
            teacher = await actor("audit-lecturer", "lecturer");
        await passwordOnly(administrator.client);
        await passwordOnly(peerAdmin.client);
        await passwordOnly(manager.client);
        for (const [who, mayClear] of [[administrator, true], [peerAdmin, true], [manager, false]]) {
            const result = await checked(who.client.rpc("admin_audit_events"), "Password-only activity access");
            assert.equal(auditPage(JSON.stringify(result)).can_clear, mayClear);
        }
        assert.equal((await teacher.client.rpc("admin_audit_events")).error?.code, "42501");
        for (const who of [manager, teacher])
            assert.equal((await who.client.rpc("clear_administration_activity", {p_confirm: true})).error?.code, "42501");
        await checked(
            teacher.client.auth.updateUser({
                data: {role: "admin", permissions: ["audit.read"]},
            }),
            "Editable metadata fixture",
        );
        assert.equal(
            (await teacher.client.rpc("admin_audit_events")).error?.code,
            "42501",
        );
        // Identical timestamps force the second cursor component; private JSON fields are deliberately populated.
        const label = `Fictional audit ${suffix}`,
            at = new Date(Date.now() - 3600000).toISOString(),
            ids = Array.from({length: 45}, randomUUID),
            secret = `PRIVATE audit fixture ${suffix}`;
        await checked(
            service
                .from("profiles")
                .update({display_name: label})
                .eq("id", teacher.id),
            "Name scoped audit actor",
        );
        await checked(
            service.from("audit_events").insert(
                ids.map((id) => ({
                    id,
                    actor_id: teacher.id,
                    action: "taxonomy.created",
                    resource_id: randomUUID(),
                    created_at: at,
                    details: {body: secret, gross_amount: 1000},
                })),
            ),
            "Seed same-timestamp actual audit records",
        );
        await checked(
            service.from("audit_events").insert(
                [
                    "availability.created",
                    "chat.member_added",
                    "contract.executed_version_registered",
                    "invoice.private_draft_saved",
                    "job.lifecycle.unknown",
                ].map((action) => ({
                    actor_id: teacher.id,
                    action,
                    resource_id: randomUUID(),
                    details: {body: secret},
                })),
            ),
            "Seed scoped private/unknown actions",
        );
        // The allowed projection must restrict both returned fields and the set of permitted actions.
        const first = await checked(
            administrator.client.rpc("admin_audit_events", {
                p_action: "taxonomy.created",
                p_search: label,
                p_limit: 20,
            }),
            "Read actual reduced audit page",
        );
        assert.equal(first.items.length, 20);
        assert.equal(first.has_more, true);
        assert.ok(first.items.every((item) => item.action === "taxonomy.created"));
        assert.deepEqual(Object.keys(first.items[0]).sort(), [
            "action",
            "actor_name",
            "created_at",
            "id",
            "resource_id",
        ]);
        assert.ok(!JSON.stringify(first).includes(secret));
        const all = [...first.items];
        let page = first;
        while (page.has_more) {
            page = await checked(
                peerAdmin.client.rpc("admin_audit_events", {
                    p_from: first.from,
                    p_to: first.to,
                    p_action: "taxonomy.created",
                    p_search: label,
                    p_limit: 20,
                    p_before_at: page.next_cursor.at,
                    p_before_id: page.next_cursor.id,
                }),
                "Read the second administrator’s next cursor",
            );
            all.push(...page.items);
        }
        assert.deepEqual(
            all.map((item) => item.id),
            [...ids].sort().reverse(),
        );
        const exportArgs = {p_from: first.from, p_to: first.to, p_action: "taxonomy.created", p_search: label};
        for (const [who, get] of [[administrator, false], [manager, true]]) {
            const exported = await checked(
                who.client.rpc("export_admin_audit_events", exportArgs, {get}),
                "Export the complete authorized native audit snapshot",
            );
            assert.deepEqual(exported, {
                format: "luminovia.audit.export", version: 1,
                from: first.from, to: first.to, items: all,
            });
        }
        assert.equal((await teacher.client.rpc("export_admin_audit_events", exportArgs)).error?.code, "42501");
        assert.equal(
            (
                await checked(
                    administrator.client.rpc("admin_audit_events", {p_search: secret}),
                    "Private JSON never searched",
                )
            ).items.length,
            0,
        );
        assert.equal(
            (
                await administrator.client.rpc("admin_audit_events", {
                    p_action: "invoice.private_draft_saved",
                })
            ).error?.code,
            "22023",
        );
        assert.equal(
            (
                await administrator.client.rpc("admin_audit_events", {
                    p_from: "2000-01-01T00:00:00Z",
                    p_to: "2020-01-01T00:00:00Z",
                })
            ).error?.code,
            "22023",
        );
        // Read access grants no direct write access; later role revocation must take effect with the old token.
        const rewritten = await administrator.client
            .from("audit_events")
            .update({action: "taxonomy.archived"})
            .eq("id", ids[0]);
        assert.ok(rewritten.error);
        assert.equal((await administrator.client.rpc("clear_administration_activity", {p_confirm: false})).error?.code, "22023");
        const cleared = clearedActivity(JSON.stringify(await checked(
            administrator.client.rpc("clear_administration_activity", {p_confirm: true}), "Confirmed activity clear",
        )));
        assert.ok(cleared.removed >= ids.length);
        const empty = await checked(manager.client.rpc("admin_audit_events"), "Read cleared activity as management");
        assert.deepEqual(empty.items, []);
        const retained = await checked(service.from("audit_events").select("id").eq("id", ids[0]), "Read retained business receipt");
        assert.deepEqual(retained, [{id: ids[0]}]);
        await checked(
            service.from("user_roles").delete().eq("user_id", peerAdmin.id),
            "Revoke only scoped administrator role",
        );
        assert.equal(
            (await peerAdmin.client.rpc("admin_audit_events")).error?.code,
            "42501",
        );
        assert.equal((await peerAdmin.client.rpc("clear_administration_activity", {p_confirm: true})).error?.code, "42501");
        await checked(
            service
                .from("profiles")
                .update({active: false})
                .eq("id", administrator.id),
            "Suspend only scoped admin",
        );
        assert.equal(
            (await administrator.client.rpc("admin_audit_events")).error?.code,
            "42501",
        );
        assert.equal((await administrator.client.rpc("clear_administration_activity", {p_confirm: true})).error?.code, "42501");
        const anonymous = createClient(url, process.env.SUPABASE_ANON_KEY, {
            auth: {persistSession: false, autoRefreshToken: false},
        });
        const denied = await anonymous.rpc("admin_audit_events");
        assert.ok(denied.error);
        assert.equal(denied.data, null);
        assert.ok((await anonymous.rpc("export_admin_audit_events", exportArgs)).error);
        assert.ok((await anonymous.rpc("clear_administration_activity", {p_confirm: true})).error);
        console.log(
            "PASS: native Auth and REST activity reads, admin-only clearing, preserved business receipts, no private JSON, keyset pagination and old-token revocation.",
        );
    },
);
