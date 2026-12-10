/** Exercise account API grants, credential lifecycle and the native planning dispatcher in isolated PostgreSQL. */
import assert from "node:assert/strict";
import { createHash, randomUUID } from "node:crypto";
import { spawn } from "node:child_process";
import { once } from "node:events";
import { setTimeout as delay } from "node:timers/promises";
import { quoteSql as q, withTestDatabase } from "./testing/database.mjs";

const read = "planning.read";
const write = "planning.write";
const textArray = (values) => `array[${values.map(q).join(",")}]::text[]`;
const json = (value) => `${q(JSON.stringify(value))}::jsonb`;

await withTestDatabase("account_api_tokens", async ({ sql, actor, container, database }) => {
  const [admin, manager, lecturer, templateId] = Array.from({ length: 4 }, () => randomUUID());
  await sql(`insert into auth.users(id,email_confirmed_at) values
      (${q(admin)},clock_timestamp()),(${q(manager)},clock_timestamp()),(${q(lecturer)},clock_timestamp());
    insert into public.user_roles(user_id,role) values
      (${q(admin)},'admin'),(${q(manager)},'management'),(${q(lecturer)},'lecturer');
    insert into public.course_templates(id,title) values (${q(templateId)},'Fictional token template');`);
  const human = (who, expression) => actor(who, `select ${expression}`).then(JSON.parse);
  const access = (user = manager, who = admin) =>
    human(who, `public.account_api_access(${q(user)})`);
  const setScopes = (scopes, previous, user = manager, who = admin) =>
    human(who, `public.set_account_api_access(${q(user)},${textArray(scopes)},${textArray(previous)})`);
  const issue = (scopes, { user = manager, days = 30 } = {}) =>
    human(admin, `public.issue_account_api_token(${q(user)},'Fictional integration',${textArray(scopes)},${days})`);
  const revoke = (id, user = manager) =>
    human(admin, `public.revoke_account_api_token(${q(user)},${q(id)})`);
  const decodeToken = (receipt) => {
    assert.match(receipt.credential, /^lvp_[0-9a-f-]{36}_[0-9a-f]{64}$/);
    const [, id, secret] = receipt.credential.split("_");
    assert.equal(receipt.token.id, id);
    return { id, secret, hash: createHash("sha256").update(secret).digest("hex") };
  };
  const command = ({ id, hash }, operation, payload) =>
    `select public.use_account_api_token(${q(id)},${q(hash)},${q(operation)},${json(payload)})`;
  const use = (token, operation, payload) =>
    sql(`begin;set local role service_role;${command(token, operation, payload)};commit;`).then(JSON.parse);
  const targets = (token, kind = "course_template") =>
    use(token, "token_planning_targets", { p_kind: kind, p_query: "Fictional token", p_limit: 2 });
  const plan = (token, operations, apply = false, request = randomUUID()) =>
    use(token, "token_planning_plan", {
      p_document: { format: "luminovia.platform.plan", version: 1, operations },
      p_request_id: request,
      p_apply: apply,
    });
  const readTemplate = { key: "read-template", kind: "course_template", action: "read", id: templateId };

  assert.deepEqual(await access(), { eligible: true, scopes: [], tokens: [] });
  await assert.rejects(access(manager, manager), /42501/);
  await assert.rejects(access(manager, lecturer), /42501/);
  assert.equal((await access(lecturer)).eligible, false);
  await assert.rejects(setScopes([read], [], lecturer), /42501/);
  await assert.rejects(issue([read]), /42501/);
  assert.deepEqual((await setScopes([write, read], [])).scopes, [read, write]);
  await assert.rejects(setScopes([read], []), /40001/);
  await assert.rejects(setScopes([read, read], [read, write]), /22023/);
  for (const days of [0, 91]) await assert.rejects(issue([read], { days }), /22023/);
  console.log("PASS API access is off by default and only an authenticated Admin can grant current eligible staff scoped access");

  const issuedRead = await issue([read]);
  const readToken = decodeToken(issuedRead);
  const writeToken = decodeToken(await issue([write]));
  const bothToken = decodeToken(await issue([read, write]));
  const overview = await access();
  assert.equal(overview.tokens.length, 3);
  assert.deepEqual(Object.keys(overview.tokens[0]).sort(), [
    "created_at", "expires_at", "id", "label", "last_used_at", "revoked_at", "scopes",
  ]);
  assert(!JSON.stringify(overview).includes(readToken.secret));
  assert.equal(await sql(`select encode(secret_hash,'hex') from private.account_api_tokens where id=${q(readToken.id)}`), readToken.hash);
  assert.equal(await sql(`select details::text ilike '%' || ${q(readToken.secret)} || '%' from public.audit_events where resource_id=${q(readToken.id)}`), "f");
  for (const role of ["anon", "authenticated", "service_role"]) {
    assert.equal(await sql(`select has_table_privilege(${q(role)}, 'private.account_api_tokens', 'SELECT')`), "f");
    assert.equal(await sql(`select has_function_privilege(${q(role)}, 'public.use_account_api_token(uuid,text,text,jsonb)', 'EXECUTE')`), role === "service_role" ? "t" : "f");
  }
  await assert.rejects(actor(manager, command(readToken, "token_planning_targets", { p_kind: "course_template" })), /42501/);
  assert.deepEqual(await targets({ ...readToken, hash: "0".repeat(64) }), { error: "PT401" });
  assert.equal((await access()).tokens.find((token) => token.id === readToken.id).last_used_at, null);
  console.log("PASS Token secrets appear once, hashes stay private, and only the service dispatcher can use them");

  const directory = await targets(readToken);
  assert.deepEqual(directory.items, [{ id: templateId, label: "Fictional token template" }]);
  assert.deepEqual(await targets(writeToken), { error: "PT403" });
  const snapshot = await plan(readToken, [readTemplate]);
  assert.equal(snapshot.results[0].values.title, "Fictional token template");
  assert.equal(snapshot.results[0].values.archived, false);
  assert(!snapshot.results[0].editable.includes("archived"));
  const update = { ...readTemplate, key: "update-template", action: "update",
    revision: snapshot.results[0].revision, values: { title: "Fictional token template revised" } };
  assert.deepEqual(await plan(writeToken, [readTemplate]), { error: "PT403" });
  assert.deepEqual(await plan(readToken, [update]), { error: "PT403" });
  assert.deepEqual(await plan(writeToken, [readTemplate, update]), { error: "PT403" });
  assert.deepEqual(await plan(bothToken, [{ ...update, kind: "company" }], true), { error: "PT403" });
  assert.deepEqual(await plan(bothToken, [{ ...readTemplate, action: "delete" }], true), { error: "PT403" });
  assert.deepEqual(await plan(bothToken, [{ ...update, values: { archived: true } }], true), { error: "PT403" });
  assert.deepEqual(await plan(bothToken, [{ ...update, kind: "job", values: { status: "published" } }]), { error: "PT403" });
  assert.deepEqual(await plan(bothToken, [readTemplate, { ...update, values: { $ref: readTemplate.key } }]), { error: "22023" });
  assert.deepEqual(await plan(bothToken, [{ ...update, kind: "job", revision: "1", values: { offer: { status: "published" } } }]), { error: "22023" });
  assert.deepEqual(await use(bothToken, "issue_account_api_token", {}), { error: "PT403" });
  assert.equal((await plan(writeToken, [update])).applied, false);
  assert.equal((await plan(readToken, [readTemplate])).results[0].values.title, "Fictional token template");
  const request = randomUUID();
  const committed = await plan(bothToken, [update], true, request);
  assert.equal(committed.applied, true);
  assert.deepEqual(await plan(bothToken, [update], true, request), committed);
  assert.deepEqual(await plan(bothToken, [update], true), { error: "PT409" });
  assert.equal((await plan(readToken, [readTemplate])).results[0].values.title, "Fictional token template revised");
  assert((await access()).tokens.find((token) => token.id === readToken.id).last_used_at);
  assert.equal(await sql(`select count(*) from public.audit_events where actor_id=${q(manager)} and resource_id=${q(templateId)} and action='catalogue.json.saved'`), "1");
  // The token still has its planning scopes while this specific native course
  // permission is gone. Keeping jobs.manage must not widen course access.
  await sql("delete from public.role_permissions where role='management' and permission='courses.manage'");
  assert.equal((await access()).eligible, true);
  assert.deepEqual((await targets(readToken)).items, []);
  assert.deepEqual(await plan(readToken, [readTemplate]), { error: "42501" });
  assert.deepEqual(await plan(bothToken, [update], true, request), { error: "42501" });
  await sql("insert into public.role_permissions(role,permission) values('management','courses.manage')");
  console.log("PASS Independent read and write scopes preserve allowlisted native targets, revisions, previews, receipts and audit actors");

  const sentinel = { role: "service_role", sub: lecturer, route: "sentinel" };
  for (const kind of ["course_template", "lecturer"])
    assert.equal(await sql(`begin;set local role service_role;
      set local request.jwt.claims=${q(JSON.stringify(sentinel))};
      set local request.jwt.claim.sub=${q(lecturer)};
      set local request.jwt.claim.role='service_role';
      ${command(readToken,"token_planning_targets",{ p_kind: kind })};
      select (auth.jwt()->>'route'='sentinel' and auth.uid()=${q(lecturer)}
        and current_setting('request.jwt.claim.role')='service_role');
      commit;`).then((out) => out.split("\n").at(-1)), "t");
  await sql(`update private.account_api_tokens set window_requests=59,window_started_at=clock_timestamp() where id=${q(readToken.id)}`);
  assert.deepEqual(await targets(readToken, "lecturer"), { error: "PT403" });
  assert.deepEqual(await targets(readToken), { error: "PT429" });
  await sql(`update private.account_api_tokens set window_started_at=clock_timestamp()-interval '61 seconds' where id=${q(readToken.id)}`);
  assert.equal((await targets(readToken)).items[0].id, templateId);
  console.log("PASS Caller identity is transaction-local and failed valid-key calls count toward the bounded rate limit");

  await assert.rejects(revoke(bothToken.id, admin), /42501/);
  // Hold a real uncommitted scope change until the machine request is observed
  // waiting on that account. The result must reflect the winning revocation.
  const holder = spawn("docker", ["exec", "-i", container, "psql", "-U", "postgres",
    "-d", database, "-X", "-qAt", "-v", "ON_ERROR_STOP=1"], {stdio: ["pipe", "pipe", "inherit"]});
  const exit = once(holder, "close");
  void exit.catch(() => {});
  let output = "";
  holder.stdout.setEncoding("utf8");
  holder.stdout.on("data", (value) => { output += value; });
  const holderName = `account_api_holder_${randomUUID().slice(0, 8)}`;
  const waiterName = `account_api_waiter_${randomUUID().slice(0, 8)}`;
  holder.stdin.write(`begin;set local application_name=${q(holderName)};
    set local idle_in_transaction_session_timeout='15s';set local role authenticated;
    set local request.jwt.claims=${q(JSON.stringify({ sub: admin, role: "authenticated", aal: "aal1" }))};
    select public.set_account_api_access(${q(manager)},${textArray([read])},${textArray([read, write])});\n\\echo NARROWED\n`);
  let waiting;
  try {
    const deadline = Date.now() + 7000;
    while (!output.includes("NARROWED") && Date.now() < deadline) await delay(20);
    assert.ok(output.includes("NARROWED"), "The uncommitted scope update must finish before the concurrent token call");
    waiting = sql(`begin;set local application_name=${q(waiterName)};
      set local statement_timeout='10s';set local role service_role;
      ${command(bothToken, "token_planning_plan", {
        p_document: {format: "luminovia.platform.plan", version: 1, operations: [update]},
        p_request_id: request, p_apply: true,
      })};commit;`).then(JSON.parse);
    void waiting.catch(() => {});
    let blocked = false;
    const waitDeadline = Date.now() + 5000;
    while (!blocked && Date.now() < waitDeadline) {
      blocked = await sql(`select exists(select 1 from pg_stat_activity waiter join pg_stat_activity holder
        on holder.pid=any(pg_blocking_pids(waiter.pid)) where waiter.application_name=${q(waiterName)}
        and holder.application_name=${q(holderName)})`) === "t";
      if (!blocked) await delay(20);
    }
    assert.ok(blocked, "The token call must wait on the scope change transaction");
    holder.stdin.end("commit;\n\\q\n");
    assert.equal((await exit)[0], 0);
    assert.deepEqual(await waiting, { error: "PT401" });
  } finally {
    if (!holder.stdin.destroyed && !holder.stdin.writableEnded) holder.stdin.end("rollback;\n\\q\n");
    await exit;
    await waiting?.catch(() => {});
  }
  assert.deepEqual(await targets(bothToken), { error: "PT401" });
  assert.deepEqual(await targets(writeToken), { error: "PT401" });
  await setScopes([read, write], [read]);
  assert.deepEqual(await targets(bothToken), { error: "PT401" });
  const expiryTest = decodeToken(await issue([read]));
  await sql(`update private.account_api_tokens set expires_at=clock_timestamp()-interval '1 second' where id=${q(expiryTest.id)}`);
  assert.deepEqual(await targets(expiryTest), { error: "PT401" });
  await sql(`update auth.users set email_confirmed_at=null where id=${q(manager)}`);
  assert.equal((await access()).eligible, false);
  await assert.rejects(issue([read]), /42501/);
  assert.deepEqual(await targets(readToken), { error: "PT401" });
  await sql(`update auth.users set email_confirmed_at=clock_timestamp() where id=${q(manager)}`);
  await sql(`update public.profiles set active=false where id=${q(manager)}`);
  assert.deepEqual(await targets(readToken), { error: "PT401" });
  assert.equal((await access()).eligible, false);
  await sql(`update public.profiles set active=true where id=${q(manager)};
    delete from public.user_roles where user_id=${q(manager)} and role='management'`);
  assert.deepEqual(await targets(readToken), { error: "PT401" });
  await assert.rejects(issue([read]), /42501/);
  const revoked = await revoke(readToken.id);
  assert(revoked.revoked_at);
  assert.deepEqual(await revoke(readToken.id), revoked);
  await setScopes([], [read, write]);
  console.log("PASS Scope removal permanently revokes affected tokens; live expiry, email confirmation, suspension and role removal deny existing credentials");

  await setScopes([read], [], admin);
  const adminToken = decodeToken(await issue([read], { user: admin }));
  assert.equal((await targets(adminToken)).items[0].id, templateId);
  // The machine request must never acquire or simulate the administrator's MFA session.
  await sql(`update private.privileged_authenticator_policy set mode='required' where singleton`);
  assert.deepEqual(await targets(adminToken), { error: "PT401" });
  await assert.rejects(access(admin), /42501/);
  console.log("PASS Enforcing privileged MFA blocks administration without proof and blocks old machine tokens for that identity");
});
