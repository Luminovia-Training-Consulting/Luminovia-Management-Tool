/** Verify platform deletion and calendar adapters with the native PostgreSQL dispatcher. */
import assert from "node:assert/strict";
import { randomUUID } from "node:crypto";
import { quoteSql as q, withTestDatabase } from "./testing/database.mjs";

await withTestDatabase(
  "platform_json_deletion",
  async ({ sql, actor }) => {
    const [admin, manager, lecturer, job, document, version, company, contact] =
      Array.from({ length: 8 }, randomUUID);
    const roles = [
      [admin, "admin"],
      [manager, "management"],
      [lecturer, "lecturer"],
    ];
    const path = `${admin}/${document}/${version}`;
    await sql(`
    insert into auth.users(id,email,email_confirmed_at) values
      ${roles.map(([id]) => `(${q(id)},${q(`${id}@example.invalid`)},now())`).join(",")};
    insert into public.user_roles(user_id,role) values
      ${roles.map(([id, role]) => `(${q(id)},${q(role)})`).join(",")};
    insert into public.organisations(id,name) values (${q(company)},'Fictional JSON company');
    insert into public.organisation_contacts(id,organisation_id,name)
      values (${q(contact)},${q(company)},'Fictional assigned contact');
    insert into private.company_dispatch_settings(organisation_id,contact_id)
      values (${q(company)},${q(contact)});
    insert into public.jobs(id,title,customer_name,delivery_type,status,amount,total_amount,currency,rate_unit,terms)
      values (${q(job)},'Fictional JSON job','Fictional JSON company','online','draft',100,100,'EUR','fixed_total','Fictional terms');
    insert into public.documents(id,owner_id,uploaded_by,scope,kind,job_id,original_name,mime_type,size_bytes,status,client_id)
      values (${q(document)},${q(admin)},${q(admin)},'job_before','material',${q(job)},'Fictional attachment.txt',
        'text/plain',100,'clean',${q(randomUUID())});
    insert into public.document_versions(id,document_id,uploaded_by,client_id,version,object_path,original_name,mime_type,size_bytes,sha256,status)
      values (${q(version)},${q(document)},${q(admin)},${q(randomUUID())},1,${q(path)},'Fictional attachment.txt',
        'text/plain',100,repeat('c',64),'clean');
    update public.documents set current_version_id=${q(version)} where id=${q(document)};
    create schema storage;
    create table storage.objects(bucket_id text,name text,primary key(bucket_id,name));
    create trigger permanent_deletion_storage_fence before insert or update on storage.objects
      for each row execute function private.guard_deleted_storage_path();
    insert into storage.objects values ('portal-clean',${q(path)}),('portal-quarantine',${q(path)});
  `);

    // Use only the real authenticated dispatcher for planning and confirmation.
    const plan = async (
      who,
      operations,
      apply = false,
      request = randomUUID(),
    ) => {
      const data = {
        format: "luminovia.platform.plan",
        version: 1,
        operations,
      };
      return JSON.parse(
        await actor(
          who,
          `select public.platform_json_plan(${q(JSON.stringify(data))},${q(request)},${apply})`,
        ),
      );
    };
    const removal = (kind, id) => ({
      key: "permanent",
      kind,
      action: "delete",
      id,
    });
    const authorize = (operation, revision) => ({
      ...operation,
      revision,
      values: { confirmation: "DELETE" },
    });
    const run = async (who, operation, apply = false, request) =>
      (await plan(who, [operation], apply, request)).results[0];
    const pendingCount = () =>
      sql("select count(*) from private.deletion_operations");
    const scopeRowCount = () =>
      sql("select count(*) from private.deletion_plans");

    const removeJob = removal("job", job);
    await assert.rejects(run(lecturer, removeJob), /42501/);
    await assert.rejects(run(manager, removeJob), /42501/);
    await assert.rejects(run(admin, removal("lecturer", lecturer)), /22023/);
    const blockedContact = await run(
      manager,
      removal("company_contact", contact),
    );
    assert.equal(blockedContact.values.kind, "organisation_contact");
    assert.equal(blockedContact.values.can_confirm, false);
    assert.ok(blockedContact.values.blockers.length > 0);
    await assert.rejects(
      run(
        manager,
        authorize(removal("company_contact", contact), blockedContact.revision),
        true,
      ),
      /23503/,
    );

    const preview = await run(admin, removeJob);
    assert.match(preview.revision, /^[0-9a-f]{64}$/);
    assert.equal(preview.values.counts["public.document_versions"], 1);
    assert.equal(preview.values.requires_confirmation, true);
    assert.equal(preview.values.can_confirm, true);
    assert.equal(preview.values.plan_id, undefined);
    assert.equal(preview.values.operation_id, undefined);
    assert.equal(JSON.stringify(preview).includes(path), false);
    assert.equal(await scopeRowCount(), "0");
    assert.equal(await pendingCount(), "0");
    assert.equal(
      await sql("select count(*) from private.deletion_storage_fences"),
      "0",
    );
    await assert.rejects(
      run(admin, authorize(removeJob, preview.revision)),
      /22023/,
    );
    await assert.rejects(
      run(admin, { ...removeJob, revision: preview.revision }, true),
      /22023/,
    );
    await assert.rejects(
      plan(
        admin,
        [
          authorize(removeJob, preview.revision),
          { key: "other", kind: "job", action: "read", id: job },
        ],
        true,
      ),
      /22023/,
    );

    // A dependent row change invalidates the old fingerprint even with the same counts.
    await sql(
      `update public.documents set original_name='Reviewed attachment.txt' where id=${q(document)}`,
    );
    await assert.rejects(
      run(admin, authorize(removeJob, preview.revision), true),
      /PT409/,
    );
    assert.equal(await pendingCount(), "0");
    assert.equal(await scopeRowCount(), "0");
    const updated = await run(admin, removeJob);
    assert.notEqual(updated.revision, preview.revision);
    assert.deepEqual(updated.values.counts, preview.values.counts);
    const confirmedPlan = authorize(removeJob, updated.revision);
    const request = randomUUID();
    const [queued, replay] = await Promise.all([
      run(admin, confirmedPlan, true, request),
      run(admin, confirmedPlan, true, request),
    ]);
    assert.deepEqual(replay, queued);
    const operation = queued.values;
    assert.deepEqual(Object.keys(operation).sort(), [
      "id",
      "kind",
      "operation_id",
      "status",
    ]);
    assert.equal(operation.id, job);
    assert.equal(operation.kind, "job");
    assert.equal(operation.status, "pending");
    assert.equal(await pendingCount(), "1");
    assert.equal(
      await sql("select count(*) from private.deletion_storage_fences"),
      "2",
    );
    assert.equal(
      await sql(`select count(*) from public.jobs where id=${q(job)}`),
      "1",
    );
    assert.equal(
      await sql(
        `select count(*) from public.documents where id=${q(document)} and deleted_at is not null`,
      ),
      "1",
    );
    assert.deepEqual(await run(admin, confirmedPlan, true, request), queued);
    await assert.rejects(run(manager, confirmedPlan, true, request), /42501/);
    assert.equal(await pendingCount(), "1");

    // Resume with the ordinary authenticated operation and separate service-role
    // worker. The test owns its storage metadata; no provider credentials are used.
    const permit = JSON.parse(
      await actor(
        admin,
        `select public.deletion_execution(${q(operation.operation_id)})`,
      ),
    );
    const task = `${q(operation.operation_id)},${q(permit.permit_id)}`;
    const work = (name, args = task) =>
      sql(`begin;set local role service_role;
    set local request.jwt.claims='{"role":"service_role"}';select public._deletion_${name}(${args});commit;`);
    assert.match(await work("work"), new RegExp(path));
    await work("apply");
    await sql(`delete from storage.objects where name=${q(path)}`);
    assert.equal(
      JSON.parse(await work("complete", `${task},true,true`)).status,
      "completed",
    );
    assert.equal(
      (await run(admin, confirmedPlan, true, request)).values.status,
      "completed",
    );
    assert.equal(await pendingCount(), "1");
    assert.equal(
      await sql(`select count(*) from public.jobs where id=${q(job)}`),
      "0",
    );
    assert.equal(
      await sql(
        `select count(*) from public.document_versions where id=${q(version)}`,
      ),
      "0",
    );
    await assert.rejects(
      sql(`insert into storage.objects values ('portal-clean',${q(path)})`),
      /Permanently deleted object path/,
    );
    console.log(
      "PASS native deletion preview, protected scope, replay, and authenticated worker handoff",
    );

    const dates = {
      starts_at: "2064-03-30T01:30:00+01:00",
      ends_at: "2064-03-30T04:30:00+02:00",
      time_zone: "Europe/Berlin",
    };
    const items = [
      {
        key: "appointment",
        kind: "calendar_personal",
        action: "create",
        values: { ...dates, title: "Fictional private appointment" },
      },
      {
        key: "availability",
        kind: "calendar_availability",
        action: "create",
        values: { ...dates, kind: "available" },
      },
      {
        key: "global",
        kind: "calendar_global",
        action: "create",
        values: { ...dates, title: "Fictional global appointment" },
      },
    ];
    assert.equal((await plan(admin, items)).applied, false);
    for (const table of [
      "personal_events",
      "lecturer_availability",
      "global_events",
    ])
      assert.equal(await sql(`select count(*) from public.${table}`), "0");
    const calendarRequest = randomUUID();
    const created = await plan(admin, items, true, calendarRequest);
    assert.deepEqual(await plan(admin, items, true, calendarRequest), created);
    const [personal, availability, global] = created.results;
    const read = ({ id, kind }) => ({
      key: "lookup",
      kind,
      id,
      action: "read",
    });
    const range = ({ kind }) => ({
      key: "range",
      kind,
      action: "read",
      values: { from: "2064-03-20T00:00:00Z", to: "2064-04-04T00:00:00Z" },
    });
    for (const event of [personal, availability, global]) {
      const entry = await run(admin, read(event));
      const list = await run(admin, range(event));
      assert.equal(list.values.items[0].id, event.id);
      assert.equal(entry.revision, event.revision);
      assert.deepEqual(list.values.items[0].values, entry.values);
      assert.equal(entry.values.user_id, undefined);
    }
    assert.deepEqual((await run(manager, range(personal))).values.items, []);
    await assert.rejects(run(manager, read(personal)), /42501/);
    assert.deepEqual(
      (await run(manager, range(availability))).values.items,
      [],
    );
    await assert.rejects(
      run(admin, {
        ...range(global),
        values: { from: "2064-01-01T00:00:00Z", to: "2064-12-01T00:00:00Z" },
      }),
      /22023/,
    );
    const update = {
      key: "edit",
      kind: personal.kind,
      action: "update",
      id: personal.id,
      revision: personal.revision,
      values: { title: "Fictional revised appointment" },
    };
    assert.notEqual(
      (await run(admin, update, true)).revision,
      personal.revision,
    );
    await assert.rejects(run(admin, update, true), /40001/);
    await run(
      admin,
      {
        key: "archive",
        kind: global.kind,
        action: "archive",
        id: global.id,
        revision: global.revision,
      },
      true,
    );
    assert.equal((await run(admin, read(global))).values.archived, true);
    console.log(
      "PASS scoped calendar ranges, rollback rehearsal, atomic creation, optimistic edits and global archive",
    );
  },
  { verbose: true },
);
