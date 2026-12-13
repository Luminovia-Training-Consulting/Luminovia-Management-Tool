/** Disposable PostgreSQL/RLS checks for personal contract privacy and registration. */
import {readdir, readFile} from "node:fs/promises";
import {randomUUID} from "node:crypto";
import assert from "node:assert/strict";
import {containerSql, withMigrationReplayLock} from "./testing/database.mjs";

const container =
    process.env.PORTAL_DB_CONTAINER ?? "supabase_db_luminovia-portal";
const database = `documents_test_${randomUUID().replaceAll("-", "")}`;

const sql = containerSql(container, database);
/** Quotes controlled fixture SQL literals; identifiers have separate validation. */
const quote = (value) => `'${String(value).replaceAll("'", "''")}'`;
/** Executes the check as a specific identity so administrative fixture privileges cannot mask the tested access. */
const actor = (id, statement, aal = "aal1") =>
    sql(
        `begin;set local role authenticated;set local request.jwt.claims=${quote(JSON.stringify({sub: id, aal, role: "authenticated"}))};${statement};commit;`,
    );
const owner = randomUUID(),
    otherOwner = randomUUID(),
    manager = randomUUID(),
    manager2 = randomUUID();
/** Reserves a document version with controlled owner, size and retry context. */
const reserve = async (
    who,
    {
        subject = who,
        size = 256,
        key = randomUUID(),
        replace = null,
        name = "Fictional.pdf",
    } = {},
    aal = "aal1",
) =>
    JSON.parse(
        await actor(
            who,
            `select public.reserve_document(${quote(name)},'application/pdf',${size},'personal','contract',null,null,${quote(key)},${replace ? quote(replace) : "null"},${quote(subject)})`,
            aal,
        ),
    );
let checks = 0;
/** Counts and reports a case only after all of its assertions have completed successfully. */
const check = async (name, fn) => {
    await fn();
    checks++;
    console.log(`PASS ${name}`);
};
try {
    await sql(`create database ${database}`, "postgres");
    await sql(`create schema auth;create schema extensions;create schema storage;create table storage.buckets(id text primary key,name text,public boolean,file_size_limit bigint,allowed_mime_types text[]);create table auth.users(id uuid primary key,email text,email_confirmed_at timestamptz default now(),created_at timestamptz default clock_timestamp());
 create function auth.uid() returns uuid language sql stable as $$select (nullif(current_setting('request.jwt.claims',true),'')::jsonb->>'sub')::uuid$$;
 create function auth.jwt() returns jsonb language sql stable as $$select coalesce(nullif(current_setting('request.jwt.claims',true),'')::jsonb,'{}'::jsonb)$$;
 grant usage on schema auth to authenticated,anon,service_role;grant execute on all functions in schema auth to authenticated,anon,service_role;`);
    await withMigrationReplayLock(container, async () => {
        for (const file of (
            await readdir(new URL("../supabase/migrations/", import.meta.url))
        )
            .filter((f) => f.endsWith(".sql"))
            .sort())
            await sql(
                await readFile(
                    new URL(`../supabase/migrations/${file}`, import.meta.url),
                    "utf8",
                ),
            );
    });
    await sql(
        `insert into auth.users(id) values ${[owner, otherOwner, manager, manager2].map((id) => `('${id}')`).join(",")};insert into public.user_roles(user_id,role) values('${owner}','lecturer'),('${otherOwner}','lecturer'),('${manager}','admin'),('${manager2}','management');`,
    );
    await check(
        "Owner-only contract records and restricted manager registration metadata",
        async () => {
            const contract = await reserve(owner);
            await sql(
                `update public.document_versions set status='clean',sha256='${"a".repeat(64)}' where id='${contract.version_id}'; update public.documents set status='clean' where id='${contract.document_id}'`,
            );
            for (const [who, aal, expected] of [
                [owner, "aal1", "1"],
                [otherOwner, "aal1", "0"],
                [manager, "aal1", "0"],
                [manager2, "aal1", "0"],
            ]) {
                assert.equal(
                    await actor(
                        who,
                        `select count(*) from public.documents where id='${contract.document_id}'`,
                        aal,
                    ),
                    expected,
                );
                assert.equal(
                    await actor(
                        who,
                        `select count(*) from public.document_versions where id='${contract.version_id}'`,
                        aal,
                    ),
                    expected,
                );
            }
            assert.equal(
                await actor(
                    manager,
                    `select count(*) from public.contract_registration_candidates('${owner}') where version_id='${contract.version_id}'`,
                    "aal1",
                ),
                "1",
            );
            await assert.rejects(
                actor(
                    otherOwner,
                    `select * from public.contract_registration_candidates('${owner}')`,
                ),
                /required/i,
            );
            await assert.rejects(
                actor(
                    manager,
                    `select private.reserve_document_before_contract_owner('x.pdf','application/pdf',1,'personal','contract',null,null,'${randomUUID()}',null,'${owner}')`,
                    "aal1",
                ),
                /permission denied/,
            );
            const legacy = randomUUID(),
                legacyVersion = randomUUID(),
                client = randomUUID();
            await sql(
                `insert into public.documents(id,owner_id,uploaded_by,scope,kind,original_name,mime_type,size_bytes,status,client_id) values('${legacy}','${owner}','${manager2}','personal','contract','Legacy.pdf','application/pdf',1,'clean','${client}');insert into public.document_versions(id,document_id,uploaded_by,client_id,version,object_path,original_name,mime_type,size_bytes,status,sha256) values('${legacyVersion}','${legacy}','${manager2}','${client}',1,'${owner}/${legacyVersion}','Legacy.pdf','application/pdf',1,'clean','${"b".repeat(64)}');update public.documents set current_version_id='${legacyVersion}' where id='${legacy}'`,
            );
            assert.equal(
                await actor(
                    manager,
                    `select count(*) from public.documents where id='${legacy}'`,
                    "aal1",
                ),
                "0",
            );
            assert.equal(
                await actor(
                    owner,
                    `select count(*) from public.documents where id='${legacy}'`,
                ),
                "1",
            );
            // A confirmed owner deletion must hide the candidate even from a
            // privileged registration query that intentionally bypasses table RLS.
            const preview = JSON.parse(
                await actor(
                    owner,
                    `select public.deletion_preview('document','${contract.document_id}')`,
                    "aal1",
                ),
            );
            await actor(
                owner,
                `select public.deletion_confirm('${preview.plan_id}','${randomUUID()}','DELETE')`,
                "aal1",
            );
            assert.equal(
                await actor(
                    manager,
                    `select count(*) from public.contract_registration_candidates('${owner}') where version_id='${contract.version_id}'`,
                    "aal1",
                ),
                "0",
            );
            assert.equal(
                await actor(
                    owner,
                    `select private.can_access_document('${contract.document_id}')`,
                    "aal1",
                ),
                "f",
            );
            await assert.rejects(
                actor(
                    manager,
                    `select private.can_access_document_before_contract_owner('${contract.document_id}')`,
                    "aal1",
                ),
                /permission denied/,
            );
            const adminUpload = await reserve(
                manager,
                {subject: owner, name: "Fictional admin uploaded.pdf", size: 512},
                "aal1",
            );
            const managementUpload = await reserve(
                manager2,
                {subject: owner, name: "Fictional management uploaded.pdf", size: 768},
                "aal1",
            );
            await sql(
                `update public.document_versions set status='clean',sha256='${"c".repeat(64)}' where id='${adminUpload.version_id}';update public.documents set status='clean' where id='${adminUpload.document_id}';update public.document_versions set status='clean',sha256='${"d".repeat(64)}' where id='${managementUpload.version_id}';update public.documents set status='clean' where id='${managementUpload.document_id}'`,
            );
            assert.equal(
                await actor(
                    manager,
                    `select count(*) from public.documents where id='${adminUpload.document_id}'`,
                    "aal1",
                ),
                "1",
            );
            assert.equal(
                await actor(
                    manager2,
                    `select count(*) from public.documents where id='${adminUpload.document_id}'`,
                    "aal1",
                ),
                "0",
            );
            assert.equal(
                await actor(
                    manager2,
                    `select count(*) from public.documents where id='${managementUpload.document_id}'`,
                    "aal1",
                ),
                "1",
            );
            assert.equal(
                await actor(
                    owner,
                    `select count(*) from public.document_versions where id='${adminUpload.version_id}' or id='${managementUpload.version_id}'`,
                    "aal1",
                ),
                "2",
            );
            assert.equal(
                await actor(
                    otherOwner,
                    `select count(*) from public.documents where id in ('${adminUpload.document_id}','${managementUpload.document_id}')`,
                    "aal1",
                ),
                "0",
            );
            assert.equal(
                await actor(
                    manager,
                    `select count(*) from public.contract_registration_candidates('${owner}') where version_id='${adminUpload.version_id}' or version_id='${managementUpload.version_id}'`,
                    "aal1",
                ),
                "2",
            );
            await assert.rejects(
                reserve(otherOwner, {subject: owner}, "aal1"),
                /Contract management required/,
            );
            const registered = await actor(
                manager,
                `select public.register_executed_contract('${owner}','Fictional agreement registered by staff','${adminUpload.version_id}',timestamptz '2026-01-01 00:00:00+00',null,'master',null,'${randomUUID()}')`,
                "aal1",
            );
            assert.match(registered, /^[0-9a-f-]{36}$/i);
            const registeredOwner = await sql(
                `select user_id from public.contracts where id='${registered}' and document_version_id='${adminUpload.version_id}' and registered_by='${manager}'`,
            );
            assert.equal(registeredOwner, owner);
            const onBehalfAudit = await sql(
                `select count(*) from public.audit_events where actor_id='${manager}' and action='document.contract_uploaded_on_behalf' and resource_id='${adminUpload.document_id}'`,
            );
            assert.equal(onBehalfAudit, "1");
        },
    );
    await check("Personal upload requires staff activation and leaves the queue exactly once", async () => {
        const file = await reserve(otherOwner);
        await sql(`update public.document_versions set status='clean',sha256='${"c".repeat(64)}' where id='${file.version_id}';update public.documents set status='clean' where id='${file.document_id}'`);
        const activate = (key) => `select public.register_executed_contract('${otherOwner}','Reviewed agreement','${file.version_id}',timestamptz '2026-01-01 00:00:00+00',null,'master',null,'${key}')`;
        const current = `select private.current_contract_for_interval('${otherOwner}',timestamptz '2027-01-01',timestamptz '2027-01-02') is not null`;
        await assert.rejects(actor(otherOwner, activate(randomUUID())), /permission required/);
        assert.equal(await sql(current), "f");
        const key = randomUUID();
        const id = await actor(manager2, activate(key));
        assert.equal(await actor(manager2, activate(key)), id);
        assert.equal(await sql(current), "t");
        assert.equal(await actor(manager, `select count(*) from public.contract_registration_candidates('${otherOwner}') where version_id='${file.version_id}'`), "0");
        await assert.rejects(actor(manager, activate(randomUUID())), /clean executed-contract PDF/);
    });
    console.log(`\n${checks} contract privacy database checks passed.`);
} finally {
    await sql(`drop database if exists ${database} with(force)`, "postgres");
}