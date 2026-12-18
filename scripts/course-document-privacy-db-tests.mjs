/** Exercise both optional registry installation orders in owned test databases.
 * The native fixture handles enquiry registration and its private metadata.
 * Course actions run through the historical application for lock and access checks.
 */
import assert from "node:assert/strict";
import {execFile} from "node:child_process";
import {randomUUID} from "node:crypto";
import {buildOfflineRustTool} from "./testing/academy-installation.mjs";
import { migrationNames, readMigrationText } from "./testing/migration-files.mjs";
import {applyPasswordOnlyPermissionPolicy, quoteSql as q, withTestDatabase,} from "./testing/database.mjs";

// Keep the optional metadata contract before the operational modules. The full
// composition is exercised separately by support-course-registry-db-tests.mjs.
const migrationFiles = migrationNames();
const operationalStart = migrationFiles.find((name) =>
    name.endsWith("_course_readiness.sql"),
);
const metadataContractThrough = migrationFiles
    .filter((name) => !operationalStart || name < operationalStart)
    .at(-1)
    ?.slice(0, 14);
assert.ok(
    metadataContractThrough,
    "The real course predecessor must be present.",
);
const binary = buildOfflineRustTool("--example", "course_registry_fixture");
function registryFixture(input) {
    // execFile spawns asynchronously so the opposite transaction can wait for
    // the same document. No caller-supplied SQL or connection settings cross over.
    return new Promise((resolve, reject) => {
        const child = execFile(binary, [], {
            timeout: 30_000,
            maxBuffer: 64 * 1024,
            env: {PATH: process.env.PATH},
        }, (error, stdout, stderr) => {
            if (error) {
                const code = stderr.trim();
                reject(new Error(/^[0-9A-Z]{5}$/.test(code) ? code : "Registry fixture failed"));
            } else resolve(stdout.trim());
        });
        child.stdin.on("error", () => reject(new Error("Registry fixture input failed")));
        child.stdin.end(JSON.stringify(input));
    });
}
const fixture = await registryFixture({action: "schema"});
assert(fixture.endsWith(";"));
let count = 0;
for (const moduleFirst of [false, true]) {
    await withTestDatabase(
        "course_privacy",
        async ({sql, actor, container, database}) => {
            // In one order the optional module predates course_resources itself. In the
            // other order the root migration must operate safely with no module present.
            if (moduleFirst) {
                await sql(fixture);
                for (const file of migrationFiles.filter(
                    (file) =>
                        file.slice(0, 14) > "20261116091014" &&
                        file.slice(0, 14) <= metadataContractThrough,
                ))
                    await sql(await readMigrationText(file));
            }
            await applyPasswordOnlyPermissionPolicy(sql);
            const check = async (name, fn) => {
                await fn();
                count++;
                console.log(
                    `PASS ${moduleFirst ? "module-first" : "root-first"}: ${name}`,
                );
            };
            const [manager, learner, template, run, enquiry, org] = Array.from(
                {length: 6},
                randomUUID,
            );
            await sql(
                `insert into auth.users(id, email)
                 values (${q(manager)}, 'manager@example.invalid'),
                        (${q(learner)}, 'learner@example.invalid');
                insert into public.user_roles
                values (${q(manager)}, 'admin'),
                       (${q(learner)}, 'participant');
                insert into public.organisations(id, name)
                values (${q(org)}, 'Fictional privacy academy');
                insert into public.course_templates(id, title)
                values (${q(template)}, 'Fictional privacy course');
                insert into public.course_runs(id, template_id, organisation_id)
                values (${q(run)}, ${q(template)}, ${q(org)});
                insert into public.course_enrolments(course_run_id, user_id, status, enrolled_by)
                values (${q(run)}, ${q(learner)}, 'enrolled', ${q(manager)});`,
            );
            const rpc = async (who, name, args) =>
                JSON.parse(
                    await actor(
                        who,
                        `select to_jsonb(public.${name}(${args.join(",")}))`,
                        "aal1",
                    ),
                );
            const workspace = (who = manager) =>
                rpc(who, "course_workspace", [q(run)]);
            if (
                (await sql(
                    `select to_regprocedure('public.set_company_premium(uuid,boolean,integer,uuid)') is not null`,
                )) === "t"
            )
                await rpc(manager, "set_company_premium", [
                    q(org),
                    "true",
                    "0",
                    q(randomUUID()),
                ]);
            const share = (version, who = manager) =>
                rpc(who, "course_workspace_action", [
                    q(run),
                    q("resource_share"),
                    q(
                        JSON.stringify({
                            version_id: version,
                            audience: "participants",
                            category: "material",
                        }),
                    ),
                    "0",
                ]);
            const access = (id, who = learner) =>
                rpc(who, "course_document_access", [q("resource"), q(id)]);
            const remove = (id) =>
                rpc(manager, "course_workspace_action", [
                    q(run),
                    q("resource_remove"),
                    q(JSON.stringify({id})),
                    "0",
                ]);
            const createDocument = async (owner = manager) => {
                const [id, version] = [randomUUID(), randomUUID()];
                await sql(
                    `insert into public.documents(id, owner_id, uploaded_by, scope, kind, original_name, mime_type, size_bytes, status, client_id)
                     values (${q(id)}, ${q(owner)}, ${q(owner)}, 'personal', 'material', 'Fictional.pdf', 'application/pdf', 10, 'clean', ${q(randomUUID())});
                    insert into public.document_versions(id, document_id, uploaded_by, client_id, version, object_path, original_name, mime_type, size_bytes, status, sha256)
                    values (${q(version)}, ${q(id)}, ${q(owner)}, ${q(randomUUID())}, 1, ${q("fictional/" + version)}, 'Fictional.pdf', 'application/pdf', 10, 'clean', ${q("a".repeat(64))});
                    update public.documents
                    set current_version_id=${q(version)}
                    where id = ${q(id)};`,
                );
                return {id, version};
            };
            await check(
                "normal exact V1 personal material remains available without owner document RLS",
                async () => {
                    const doc = await createDocument();
                    const resource = (await share(doc.version)).id;
                    assert.equal((await access(resource)).id, doc.version);
                    assert.equal(
                        await actor(
                            learner,
                            `select count(*)
                             from public.documents
                             where id = ${q(doc.id)}`,
                        ),
                        "0",
                    );
                    assert.equal(
                        (await workspace(learner)).resources[0].version_id,
                        doc.version,
                    );
                    await remove(resource);
                },
            );
            if (!moduleFirst) await sql(fixture);
            await sql(
                `insert into private.website_enquiries(id)
                 values (${q(enquiry)})`,
            );
            const attach = async (doc, {
                who = manager,
                expected = 1,
                request = randomUUID(),
                label = "Fictional purpose",
                tag = "registry",
                hold = false,
            } = {}) => {
                const id = await registryFixture({
                    action: "attach", container, database, actor: who, enquiry,
                    version: doc.version, expected, request, label, tag, hold,
                });
                assert.match(id, /^[0-9a-f]{8}(?:-[0-9a-f]{4}){3}-[0-9a-f]{12}$/);
                return id;
            };
            await check(
                "enquiry registration requires management permission and a reviewed label",
                async () => {
                    const owned = await createDocument(learner);
                    await assert.rejects(attach(owned, {who: learner}), /42501/);
                    await assert.rejects(attach(owned), /42501/);
                    const doc = await createDocument();
                    for (const label of ["   ", "a".repeat(201)])
                        await assert.rejects(attach(doc, {label}), /22023/);
                    assert.equal(
                        await sql("select count(*) from private.website_enquiry_attachment_requests"),
                        "0",
                    );
                },
            );
            for (const registry of [
                "support_attachments",
                "website_enquiry_attachments",
                "accounting_customer_invoices",
            ]) {
                await check(
                    `${registry}: selector, creation, old resource and gateway fail closed`,
                    async () => {
                        const doc = await createDocument();
                        const resource = (await share(doc.version)).id;
                        // This privileged metadata insert models pre-fix historical coexistence;
                        // it deliberately does not claim a public domain registration permits it.
                        await sql(
                            registry === "website_enquiry_attachments"
                                ? `insert into private.${registry}(enquiry_id, document_id, version_id, label, attached_by)
                                   values (${q(enquiry)}, ${q(doc.id)}, ${q(doc.version)}, 'Legacy fixture', ${q(manager)})`
                                : `insert into private.${registry}(document_id)
                                   values (${q(doc.id)})`,
                        );
                        assert.ok(
                            !(await workspace()).share_options.some(
                                (v) => v.id === doc.version,
                            ),
                        );
                        assert.ok(
                            !(await workspace(learner)).resources.some(
                                (r) => r.id === resource,
                            ),
                        );
                        await assert.rejects(share(doc.version), /42501/);
                        await assert.rejects(access(resource), /42501/);
                        await assert.rejects(
                            sql(
                                `insert into private.course_resources(run_id, version_id, audience, category, created_by)
                                 values (${q(run)}, ${q(doc.version)}, 'all', 'material', ${q(manager)})`,
                            ),
                            /42501/,
                        );
                        // Withdrawing an invalid historical association remains possible, but
                        // restoring it is another guarded resource registration.
                        await remove(resource);
                        await assert.rejects(
                            sql(
                                `update private.course_resources
                                 set removed_at=null
                                 where id = ${q(resource)}`,
                            ),
                            /42501/,
                        );
                    },
                );
            }
            await check(
                "native enquiry registration refuses active and removed course history",
                async () => {
                    for (const removed of [false, true]) {
                        const doc = await createDocument();
                        const resource = (await share(doc.version)).id;
                        if (removed) await remove(resource);
                        await assert.rejects(attach(doc), /42501/);
                        assert.equal(
                            await sql(
                                `select count(*)
                                 from private.website_enquiry_attachments
                                 where document_id = ${q(doc.id)}`,
                            ),
                            "0",
                        );
                    }
                },
            );
            await check(
                "native enquiry registration before course share is private",
                async () => {
                    const doc = await createDocument();
                    const special = {request: randomUUID(), label: "Dossier d’École 'Test' ㊀\n\\q"};
                    const registered = await attach(doc, special);
                    assert.equal(await attach(doc, special), registered);
                    await assert.rejects(share(doc.version), /42501/);
                    assert.ok(
                        !(await workspace()).share_options.some(
                            (v) => v.id === doc.version,
                        ),
                    );
                },
            );
            await check(
                "exact retries keep a single attachment, request, event and audit receipt",
                async () => {
                    const doc = await createDocument();
                    const retry = {request: randomUUID(), expected: 2};
                    const [id, concurrent] = await Promise.all([
                        attach(doc, {...retry, label: "  Fictional purpose  "}),
                        attach(doc, retry),
                    ]);
                    assert.equal(concurrent, id);
                    assert.equal(await attach(doc, retry), id);
                    await assert.rejects(attach(doc, {...retry, label: "Changed"}), /22023/);
                    await assert.rejects(attach(doc, {...retry, expected: 3}), /22023/);
                    const other = await createDocument();
                    await assert.rejects(attach(other, retry), /22023/);
                    await assert.rejects(attach(other, {expected: 2}), /40001/);
                    const receipt = JSON.parse(await registryFixture({
                        action: "receipt", container, database, actor: manager, enquiry,
                        document: doc.id, version: doc.version, request: retry.request,
                        attachment: id, label: "Fictional purpose",
                    }));
                    assert.deepEqual(receipt, {version: 3, attachments: 1, requests: 1, events: 1, audits: 1});
                },
            );
            const barrier = async (tag, condition) => {
                for (let n = 0; n < 100; n++) {
                    if (
                        (await sql(
                            `select exists(select 1 from pg_stat_activity where datname = current_database() and application_name = ${q(tag)} and ${condition})`,
                        )) === "t"
                    )
                        return;
                    await new Promise((resolve) => setTimeout(resolve, 20));
                }
                assert.fail(`Controlled ${condition} barrier not observed`);
            };
            await check(
                "enquiry registration lock commits before waiting course action is rechecked",
                async () => {
                    const tag = "private_registration_" + randomUUID();
                    const other = await createDocument();
                    const pending = Promise.allSettled([
                        attach(other, {expected: 3, label: "Race purpose", tag, hold: true}),
                    ]);
                    await barrier(tag, "state='idle in transaction' and query like '%registry_hold%'");
                    const waiter = tag + "_wait";
                    const waiting = Promise.allSettled([
                        actor(
                            manager,
                            `select set_config('application_name',${q(waiter)},true);select public.course_workspace_action(${q(run)},'resource_share',${q(JSON.stringify({version_id: other.version, audience: "participants", category: "material"}))},0)`,
                            "aal1",
                        ),
                    ]);
                    await barrier(waiter, "wait_event_type='Lock'");
                    assert.equal((await pending)[0].status, "fulfilled");
                    const result = (await waiting)[0];
                    assert.equal(result.status, "rejected");
                    assert.match(result.reason.message, /42501/);
                    assert.equal(
                        await sql(
                            `select count(*)
                             from private.course_resources
                             where version_id = ${q(other.version)}`,
                        ),
                        "0",
                    );
                },
            );
            await check(
                "course share lock commits before waiting native enquiry registration sees retained history",
                async () => {
                    const doc = await createDocument();
                    const tag = "course_registration_" + randomUUID();
                    const pending = Promise.allSettled([
                        actor(
                            manager,
                            `select set_config('application_name',${q(tag)},true);select public.course_workspace_action(${q(run)},'resource_share',${q(JSON.stringify({version_id: doc.version, audience: "participants", category: "material"}))},0);select pg_sleep(2)`,
                            "aal1",
                        ),
                    ]);
                    await barrier(tag, "wait_event='PgSleep'");
                    const waiter = tag + "_wait";
                    const waiting = Promise.allSettled([
                        attach(doc, {expected: 4, tag: waiter}),
                    ]);
                    await barrier(waiter, "wait_event_type='Lock'");
                    assert.equal((await pending)[0].status, "fulfilled");
                    const result = (await waiting)[0];
                    assert.equal(result.status, "rejected");
                    assert.match(result.reason.message, /42501/);
                    assert.equal(
                        await sql(
                            `select count(*)
                             from private.website_enquiry_attachments
                             where document_id = ${q(doc.id)}`,
                        ),
                        "0",
                    );
                },
            );
            await check(
                "new helpers are private and course wrappers keep current capability/permission",
                async () => {
                    await assert.rejects(
                        actor(
                            manager,
                            "select private.course_document_is_dedicated(null)",
                            "aal1",
                        ),
                        /42501/,
                    );
                    assert.equal((await workspace()).access.manager, true);
                    await sql(
                        `update public.profiles
                         set active= false
                         where id = ${q(manager)}`,
                    );
                    await assert.rejects(workspace(), /42501/);
                },
            );
        },
        {
            migrationsThrough: moduleFirst
                ? "20261116091014"
                : metadataContractThrough,
        },
    );
}
console.log(
    `Passed ${count} course privacy PostgreSQL groups (native registry + course actions).`,
);
