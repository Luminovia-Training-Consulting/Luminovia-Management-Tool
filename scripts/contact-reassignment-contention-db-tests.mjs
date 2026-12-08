/** Check concurrent contact assignment and reviewed reassignment on an isolated PostgreSQL clone. */
import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { randomUUID } from "node:crypto";
import { once } from "node:events";
import { createInterface } from "node:readline";
import { quoteSql as q, withTestDatabase } from "./testing/database.mjs";
import { collectUtf8 } from "./testing/utf8-stream.mjs";

await withTestDatabase("contact_reassignment_contention", async ({ sql, actor, container, database }) => {
  const [manager, company, source, replacement, template, existingRun, pendingRun] =
    Array.from({ length: 7 }, randomUUID);
  await sql(`insert into auth.users(id,email) values(${q(manager)},'contention@example.invalid');
    insert into public.user_roles(user_id,role) values(${q(manager)},'admin');
    insert into public.organisations(id,name) values(${q(company)},'Fictional contacts company');
    insert into public.organisation_contacts(id,organisation_id,name) values
      (${q(source)},${q(company)},'Fictional source'),(${q(replacement)},${q(company)},'Fictional replacement');
    insert into public.course_templates(id,title) values(${q(template)},'Fictional course template');
    insert into public.course_runs(id,template_id,organisation_id) values
      (${q(existingRun)},${q(template)},${q(company)}),(${q(pendingRun)},${q(template)},${q(company)});
    insert into private.course_workspace_settings(run_id,contact_id,version) values(${q(existingRun)},${q(source)},1);`);

  const preview = () => actor(manager, `select public.deletion_preview('organisation_contact',${q(source)})`).then(JSON.parse);
  const reviewed = await preview();
  const transfer = (plan) => actor(manager, `set local lock_timeout='3s';
    select public.reassign_organisation_contact(${q(plan.plan_id)},${q(replacement)})`).then(JSON.parse);
  assert.equal(reviewed.contact_reassignment.course_count, 1);

  // Hold a source contact before writing course settings, in the same order as
  // applying a training operational preset. A positive marker proves the lock.
  const writer = spawn("docker", [
    "exec", "-i", container, "psql", "-U", "postgres", "-d", database,
    "-X", "-qAt", "-v", "ON_ERROR_STOP=1",
  ]);
  const closed = once(writer, "close");
  void closed.catch(() => {});
  const errors = collectUtf8(writer.stderr);
  const output = createInterface({ input: writer.stdout })[Symbol.asyncIterator]();
  try {
    writer.stdin.write(`begin;set local statement_timeout='5s';set local idle_in_transaction_session_timeout='15s';
      select 'contact locked' from public.organisation_contacts where id=${q(source)} for share;\n`);
    assert.equal((await output.next()).value, "contact locked");
    await assert.rejects(transfer(reviewed), /40001: Contact assignments are being edited/);
    writer.stdin.end(`insert into private.course_workspace_settings(run_id,contact_id,version)
      values(${q(pendingRun)},${q(source)},1);commit;\n`);
  } finally {
    if (!writer.stdin.writableEnded) writer.stdin.end("rollback;\n");
    assert.equal((await closed)[0], 0, errors());
  }

  await assert.rejects(transfer(reviewed), /40001: Preview changed/);
  const current = await preview();
  assert.equal(current.contact_reassignment.course_count, 2);
  assert.deepEqual(await transfer(current), { course_count: 2, company_default_count: 0 });
  assert.equal(await sql(`select count(*) from private.course_workspace_settings
    where contact_id=${q(replacement)} and version=2`), "2");
  assert.equal(await sql(`select count(*) from public.audit_events where resource_id=${q(source)}
    and action='organisation.contact.reassigned'`), "1");
  console.log("PASS concurrent contact assignment commits and reassignment requires a fresh review");
});
