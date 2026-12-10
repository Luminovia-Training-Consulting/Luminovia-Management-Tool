/** Replay the real role upgrade with legacy accounts and immutable audience records. */
import assert from "node:assert/strict";
import { randomUUID } from "node:crypto";
import { readFile } from "node:fs/promises";
import { quoteSql as q, withTestDatabase } from "./testing/database.mjs";

const migration = new URL(
  "../supabase/migrations/20261210100100_retire_owner_account_role.sql",
  import.meta.url,
);

await withTestDatabase(
  "retire_owner",
  async ({ sql, actor }) => {
    const [legacy, dual, admin, manager, invitation] = Array.from(
      { length: 5 },
      randomUUID,
    );
    await sql(`
      insert into auth.users(id,email) values
        ${[legacy, dual, admin, manager].map((id) => `(${q(id)},${q(`${id}@example.invalid`)})`).join(",")};
      insert into public.user_roles(user_id,role) values
        (${q(legacy)},'owner'),(${q(legacy)},'lecturer'),
        (${q(dual)},'owner'),(${q(dual)},'admin'),(${q(admin)},'admin'),(${q(manager)},'management');
      insert into public.invitation_requests(id,actor_id,idempotency_key,email,requested_role)
      values (${q(invitation)},${q(legacy)},${q(randomUUID())},'fictional-retired-role@example.invalid','owner');
    `);
    const who = (id) =>
      actor(id, "select public.account_me()").then(JSON.parse);
    const old = await who(legacy);
    const oldAudience = {
      title_de: "Fiktive interne Mitteilung",
      title_en: "Fictional internal announcement",
      body_de: "Historischer interner Hinweis.",
      body_en: "Historical internal notice.",
      important: false,
      audience_roles: ["owner"],
      starts_at: new Date(Date.now() - 60_000).toISOString(),
      ends_at: new Date(Date.now() + 86_400_000).toISOString(),
      time_zone: "Europe/Berlin",
    };
    const announcement = (id, action, version, body = {}) =>
      actor(
        legacy,
        `select public.manage_announcement(${id ? q(id) : "null"},${q(action)},${version},${q(randomUUID())},${q(JSON.stringify(body))}::jsonb)`,
      ).then(JSON.parse);
    const draft = await announcement(null, "save", 0, oldAudience);
    const publication = await announcement(draft.id, "publish", draft.version);
    const unpublished = await announcement(null, "save", 0, oldAudience);
    const visible = (id) =>
      actor(id, "select public.announcements()").then(JSON.parse);
    assert.equal((await visible(legacy)).items.length, 1);
    assert.equal((await visible(admin)).items.length, 0);

    // A legacy account may need to recover a missing device. Its existing
    // grant is equivalent; a new account must still pass the pairing check.
    await sql(
      "update private.privileged_authenticator_policy set mode='required'",
    );
    await sql(await readFile(migration, "utf8"));
    await assert.rejects(
      sql(
        `insert into public.user_roles(user_id,role) values (${q(manager)},'admin')`,
      ),
      /55000/,
    );
    await sql(
      "update private.privileged_authenticator_policy set mode='disabled'",
    );
    const migrated = await who(legacy);
    assert.equal(migrated.profile.id, old.profile.id);
    assert.deepEqual(migrated.roles, ["admin", "lecturer"]);
    assert.deepEqual(migrated.permissions, old.permissions);
    assert.deepEqual((await who(dual)).roles, ["admin"]);
    assert.deepEqual((await who(manager)).roles, ["management"]);
    assert.equal(
      await sql(
        "select count(*) from public.role_permissions where role='owner'",
      ),
      "0",
    );
    await assert.rejects(
      sql(
        `insert into public.user_roles(user_id,role) values (${q(legacy)},'owner')`,
      ),
      /23514/,
    );
    console.log(
      "PASS Legacy administrators retain identity and permissions, including existing authenticator policy",
    );

    assert.deepEqual(
      await sql(`select jsonb_build_array(requested_role,status,superseded_at is not null)
        from public.invitation_requests where id=${q(invitation)}`).then(
        JSON.parse,
      ),
      ["owner", "failed", true],
    );
    const replacement = await actor(
      legacy,
      `select public.reserve_account_invitation('fictional-retired-role@example.invalid','Fictional administrator','admin',null,${q(randomUUID())})`,
    ).then(JSON.parse);
    assert.equal(replacement.status, "reserved");
    assert.equal(
      await sql(
        `select audience_roles from private.announcement_revisions where id=${q(publication.published.id)}`,
      ),
      "{owner}",
    );
    assert.equal((await visible(admin)).items.length, 0);
    await assert.rejects(announcement(null, "save", 0, oldAudience), /22023/);
    await assert.rejects(
      announcement(unpublished.id, "publish", unpublished.version),
      /22023/,
    );
    console.log(
      "PASS Legacy invitations cannot grant Admin and immutable announcements gain no audience",
    );

    const roleEdit = (whoId, target, role) =>
      actor(
        whoId,
        `select public.set_account_roles(${q(target)},array[${q(role)}]::text[])`,
      );
    await assert.rejects(roleEdit(manager, legacy, "lecturer"), /42501/);
    await assert.rejects(roleEdit(legacy, manager, "owner"), /22023/);
    await assert.rejects(
      actor(legacy, `select public.set_user_active(${q(admin)},false)`),
      /42501/,
    );
    const peer = await actor(
      legacy,
      `select item->'can_assign_roles', item->'can_change_active'
       from jsonb_array_elements(public.account_users('',50,0)->'items') item
       where item->>'id'=${q(admin)}`,
    );
    assert.equal(peer, "true|false");
    await roleEdit(legacy, dual, "management");
    await roleEdit(legacy, admin, "management");
    await assert.rejects(roleEdit(legacy, legacy, "lecturer"), /22023/);
    console.log(
      "PASS Management stays subordinate and the last active administrator stays protected",
    );
  },
  { migrationsThrough: "20261210100099" },
);
