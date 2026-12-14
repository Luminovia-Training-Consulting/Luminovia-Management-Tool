/** Exercise the additive invoice history contract against disposable PostgreSQL data only. */
import { invoicesDueFirst } from "../src/features/commercial/invoice-due.ts";
import { compareInvoiceHttp } from "./testing/invoice-http-fixture.mjs";
import { readFileSync } from "node:fs";
import { execFileSync } from "node:child_process";
import assert from "node:assert/strict";
import { randomUUID } from "node:crypto";
import { quoteSql as q, withTestDatabase } from "./testing/database.mjs";

const comparable = (report) =>
  JSON.parse(
    JSON.stringify(report, (key, value) =>
      ["invoiced", "outstanding", "paid"].includes(key)
        ? Number(value).toFixed(2)
        : value,
    ),
  );

// Exercise the installed d9d0bed6 boundary without slowing ordinary template runs.
const upgrade = process.argv.includes("--from-kvm-baseline");
await withTestDatabase(
  "lecturer_invoice_history",
  async ({ sql, actor, upgradeToLatest, database }) => {
    const [
      owner,
      outsider,
      staff,
      document,
      version,
      otherDocument,
      otherVersion,
    ] = Array.from({ length: 7 }, randomUUID);
    const ownFile = [document, version];
    const foreignFile = [otherDocument, otherVersion];
    await sql(`
    insert into auth.users(id,email) values ${[owner, outsider, staff]
      .map((id) => `(${q(id)},${q(id + "@example.invalid")})`)
      .join(",")};
    insert into public.user_roles(user_id,role) values
      (${q(owner)},'lecturer'),(${q(outsider)},'lecturer'),(${q(staff)},'admin');
    update public.profiles set display_name='Fictional Payee' where id=${q(owner)};
  `);
    async function file(who, [id, fileVersion]) {
      const key = randomUUID();
      await sql(`
      insert into public.documents(id,owner_id,uploaded_by,scope,kind,original_name,mime_type,size_bytes,status,client_id)
        values(${q(id)},${q(who)},${q(who)},'personal','invoice','Fictional invoice.pdf','application/pdf',100,'clean',${q(key)});
      insert into public.document_versions(id,document_id,uploaded_by,client_id,version,object_path,original_name,mime_type,size_bytes,status,sha256)
        values(${q(fileVersion)},${q(id)},${q(who)},${q(key)},1,${q(who + "/" + fileVersion)},'Fictional invoice.pdf','application/pdf',100,'clean',repeat('c',64));
      update public.documents set current_version_id=${q(fileVersion)} where id=${q(id)};
    `);
    }
    await file(owner, ownFile);
    await file(outsider, foreignFile);
    const [late, soon, paid, rejected, historical] = Array.from(
      { length: 5 },
      randomUUID,
    );
    await sql(`
    insert into public.invoices(user_id,number,issued_on,due_on,currency,total_amount,document_version_id,client_id,created_at,status,labels)
      select ${q(owner)},'FICT-HISTORY-'||seq,date '2024-01-01' + (seq % 18) * interval '1 month',
        '2027-02-01','EUR',100.01,${q(version)},gen_random_uuid(),'2026-11-15T14:30:00.123456Z','approved','{Fictional}'
      from generate_series(1,1201) seq;
    insert into public.invoices(id,user_id,number,issued_on,due_on,currency,total_amount,document_version_id,client_id,status,note,labels)
    values
      (${q(late)},${q(owner)},'Fixture urgent %_!','2026-11-01','2026-12-05','EUR',123.47,${q(version)},gen_random_uuid(),'approved','Fictional urgent detail','{Urgent}'),
      (${q(soon)},${q(owner)},'Fixture due soon','2026-11-01','2026-12-11','AUD',50.05,${q(version)},gen_random_uuid(),'approved','', '{}'),
      (${q(paid)},${q(owner)},'Fixture already paid','2026-11-01','2026-12-06','EUR',66.61,${q(version)},gen_random_uuid(),'approved','', '{}'),
      (${q(rejected)},${q(owner)},'Fixture rejected','2026-11-01','2026-12-11','EUR',30.09,${q(version)},gen_random_uuid(),'rejected','', '{}'),
      (${q(historical)},${q(owner)},'Fixture inherited date','infinity','infinity','EUR',19.03,${q(version)},gen_random_uuid(),'approved','', '{Inherited}'),
      (gen_random_uuid(),${q(outsider)},'Fixture other scope','2026-11-01','2026-12-02','CHF',30.09,${q(otherVersion)},gen_random_uuid(),'approved','', '{PrivateLabel}');
    insert into public.payment_records(invoice_id,amount,currency,paid_at,reference,recorded_by,client_id,voided_at,voided_by)
    values
      (${q(late)},23.45,'EUR','2026-12-04Z','Fictional partial payment',${q(staff)},gen_random_uuid(),null,null),
      (${q(late)},3.47,'EUR','2026-12-05Z','Fictional reversal',${q(staff)},gen_random_uuid(),'2026-12-06Z',${q(staff)}),
      (${q(paid)},66.61,'EUR','2026-12-06Z','Fictional legacy full balance',${q(staff)},gen_random_uuid(),null,null),
      (${q(rejected)},9.99,'EUR','2026-12-07Z','Fictional retained receipt',${q(staff)},gen_random_uuid(),null,null);
  `);

    const rpc = (who, expression) =>
      actor(who, `select ${expression}`).then(JSON.parse);
    const read = ({
      who = owner,
      all = false,
      day = "2026-12-10",
      filters = {},
      cursor = null,
      limit = 40,
    } = {}) =>
      rpc(
        who,
        `public.invoice_history(${all},${day ? q(day) : "null"},${q(JSON.stringify(filters))},${cursor ? q(JSON.stringify(cursor)) : "null"},${limit})`,
      );

    if (upgrade) {
      const snapshot = () =>
        Promise.all([
          rpc(owner, "public.invoice_history_overview()"),
          rpc(staff, "public.invoice_history_overview(true)"),
          rpc(staff, "public.finance_forecast('2026-12-01','2027-01-01',0)"),
          ...[
            "invoices",
            "payment_records",
            "documents",
            "document_versions",
          ].map((table) =>
            sql(
              `select md5(jsonb_agg(t order by t.id)::text) from public.${table} t`,
            ),
          ),
        ]);
      const before = await snapshot();
      assert.equal(
        await sql(
          "select to_regprocedure('public.dashboard_financial_summary(text)') is null",
        ),
        "t",
      );
      await upgradeToLatest();
      assert.deepEqual(await snapshot(), before);
      assert.ok(
        Array.isArray(
          await rpc(owner, "public.dashboard_financial_summary('inputs')"),
        ),
      );
      await assert.rejects(
        rpc(
          owner,
          "public.finance_forecast('2026-12-01','2027-01-01','browser_payments',0)",
        ),
        /42501/,
      );
      const payments = await rpc(
        staff,
        "public.finance_forecast('2026-12-01','2027-01-01','browser_payments',0)",
      );
      assert.equal(
        Number(
          payments.months.find((row) => row.currency === "EUR")
            .lecturer_invoice_payments,
        ),
        100.05,
      );
      console.log(
        "PASS populated upgrade from d9d0bed6 with unchanged invoice, payment and document records and role-scoped reports",
      );
    }

    const first = await read();
    assert.equal(first.items.length, 40);
    assert.deepEqual(
      first.items.slice(0, 2).map(({ id }) => id),
      [late, soon],
    );
    assert.equal(Number(first.items[0].paid_amount), 23.45);
    assert.ok(first.next_cursor);
    const next = await read({ cursor: first.next_cursor });
    assert.equal(next.items.length, 40);
    assert.ok(
      next.items.every(({ id }) =>
        first.items.every((previous) => previous.id !== id),
      ),
    );
    assert.equal(next.items[0].created_at, "2026-11-15T14:30:00.123456+00:00");

    for (const search of ["urgent %_!", "FICTIONAL URGENT DETAIL"])
      assert.deepEqual(
        (await read({ filters: { search } })).items.map(({ id }) => id),
        [late],
      );
    assert.equal(
      (await read({ filters: { search: "%_not_a_match" } })).items.length,
      0,
    );
    assert.deepEqual(
      (
        await read({
          filters: {
            search: "Fictional Payee",
            currency: "AUD",
            status: "approved",
          },
        })
      ).items.map(({ id }) => id),
      [soon],
    );
    assert.deepEqual(
      (await read({ filters: { label: "Urgent" } })).items.map(({ id }) => id),
      [late],
    );
    assert.deepEqual((await read({ filters: { label: "urgent" } })).items, []);

    const legacy = await rpc(
      owner,
      "coalesce((select jsonb_agg(i) from public.invoice_records() i),'[]'::jsonb)",
    );
    const allExported = [];
    for (let cursor = null; ;) {
      const page = await read({ day: null, cursor, limit: 80 });
      allExported.push(...page.items);
      cursor = page.next_cursor;
      if (!cursor) break;
    }
    assert.equal(new Set(allExported.map(({ id }) => id)).size, legacy.length);
    assert.deepEqual(
      allExported.map(({ id }) => id).sort(),
      legacy.map(({ id }) => id).sort(),
    );
    const ids = (rows) => rows.map(({ id }) => id);
    const ranked = [];
    for (let cursor = null; ;) {
      const page = await read({ cursor, limit: 80 });
      ranked.push(...ids(page.items));
      cursor = page.next_cursor;
      if (!cursor) break;
      assert.ok(page.items.length && ranked.length < legacy.length);
    }
    assert.deepEqual(ids(invoicesDueFirst(allExported, "2026-12-10")), ranked);
    const filters = { search: "Fixture" };
    const raw = await read({ day: null, filters });
    assert.equal(raw.items.length, 5);
    for (const day of ["2026-11-01", "2026-11-18", "2026-12-04", "2026-12-10"])
      assert.deepEqual(
        ids(invoicesDueFirst(raw.items, day)),
        ids((await read({ day, filters })).items),
      );
    for (const record of first.items)
      assert.deepEqual(
        record,
        legacy.find(({ id }) => id === record.id),
      );

    const overview = await rpc(owner, "public.invoice_history_overview()");
    const probe = process.env.PORTAL_INVOICE_SNAPSHOT_PROBE;
    if (probe) {
      for (const [who, all] of [
        [owner, false],
        [staff, true],
        [outsider, false],
      ]) {
        const rows = await rpc(
          who,
          `(select jsonb_agg(r) from (
        select i.id,i.user_id,i.issued_on,i.status,i.currency,i.labels,i.total_amount::text,
          array(select jsonb_build_object('id',p.id,'amount',p.amount::text)
                from public.payment_records p where p.invoice_id=i.id and p.voided_at is null
                order by p.id) entries,
          array(select jsonb_build_object('id',p.id)
                from public.payment_records p where p.invoice_id=i.id and p.voided_at is null
                order by p.id desc limit 1) last_entry
        from public.invoices i where ${all} or i.user_id=auth.uid()
      ) r)`,
        );
        const result = execFileSync(
          probe,
          [`0-${rows.length - 1}/${rows.length}`, ...(all ? [] : [who])],
          {
            input: JSON.stringify(rows),
            encoding: "utf8",
          },
        );
        const expected = await rpc(
          who,
          `public.invoice_history_overview(${all})`,
        );
        assert.deepEqual(JSON.parse(result), comparable(expected));
      }
      console.log(
        "PASS Rust invoice snapshots match SQL for both owners and staff",
      );
    }
    assert.deepEqual(overview.labels, ["Fictional", "Inherited", "Urgent"]);
    const eur = overview.totals.find(({ currency }) => currency === "EUR");
    assert.equal(eur.invoiced, "120302.09");
    assert.equal(eur.paid, "100.05");
    assert.equal(eur.outstanding, "120212.03");
    assert.equal(
      overview.months.filter(({ currency }) => currency === "EUR").length,
      12,
    );
    assert.ok(
      overview.months.every(({ month }) => /^\d{4}-\d{2}$/.test(month)),
    );

    assert.deepEqual(
      (await read({ who: outsider, filters: { label: "Urgent" } })).items,
      [],
    );
    assert.equal(
      (
        await read({
          who: staff,
          all: true,
          filters: { label: "PrivateLabel" },
        })
      ).items.length,
      1,
    );
    await assert.rejects(read({ all: true }), /42501/);
    await assert.rejects(
      rpc(owner, "public.invoice_history_overview(true)"),
      /42501/,
    );
    await assert.rejects(read({ limit: 81 }), /22023/);
    await assert.rejects(read({ cursor: {} }), /22023/);
    assert.equal(
      await sql(
        "select has_function_privilege('anon','public.invoice_history(boolean,date,jsonb,jsonb,integer)','execute')",
      ),
      "f",
    );

    await sql(`update public.profiles set active=false where id=${q(staff)}`);
    await assert.rejects(read({ who: staff, all: true }), /42501/);
    await assert.rejects(
      rpc(staff, "public.invoice_history_overview(true)"),
      /42501/,
    );

    const direct = process.env.PORTAL_INVOICE_DB_PROBE;
    if (direct) {
      // Opt in only on the owned, isolated PostgreSQL 17 Unix socket fixture.
      const socket = process.env.PORTAL_INVOICE_DB_SOCKET;
      assert.ok(socket?.startsWith("/"));
      assert.match(database, /^lecturer_invoice_history_[0-9a-f]{32}$/);
      const role = "reader_" + database.slice(-32);
      await sql(
        `create role ${role} login noinherit nosuperuser nocreatedb nocreaterole noreplication nobypassrls`,
      );
      try {
        await sql(`grant authenticated to ${role} with inherit false`);
        const check = (...cases) =>
          JSON.parse(
            execFileSync(direct, [socket, database, ...cases], {
              encoding: "utf8",
              timeout: 30000,
            }),
          );
        assert.deepEqual(check(`deny:${staff}:${randomUUID()}:aal2`), []);
        const sessions = Object.fromEntries(
          [owner, staff, outsider].map((id) => [id, randomUUID()]),
        );
        const cases = [
          { scope: "all", who: staff, aal: "aal2" },
          { scope: "deny", who: owner, aal: "aal1" },
          { scope: "own", who: outsider, aal: "aal1" },
          { scope: "own", who: owner, aal: "aal1" },
          { scope: "own", who: staff, aal: "aal2" },
          { scope: "deny", who: outsider, aal: "aal1" },
          { scope: "own-check", who: owner, aal: "aal1" },
          { scope: "all", who: staff, aal: "aal2" },
        ].map((scenario) => ({ ...scenario, session_id: randomUUID() }));
        assert.equal(
          new Set(cases.map(({ session_id }) => session_id)).size,
          cases.length,
        );
        const sessionClaims = Object.fromEntries([
          ...Object.entries(sessions).map(([who, session_id]) => [
            session_id,
            { sub: who, aal: who === staff ? "aal2" : "aal1" },
          ]),
          ...cases.map(({ who, session_id, aal }) => [
            session_id,
            { sub: who, aal },
          ]),
        ]);
        const sessionIdsUsed = [
          ...Object.values(sessions),
          ...cases.map(({ session_id }) => session_id),
        ];
        assert.equal(new Set(sessionIdsUsed).size, sessionIdsUsed.length);
        await sql(`update public.profiles set active=true where id=${q(staff)}`);
        const expected = await Promise.all(
          [
            [staff, true],
            [outsider, false],
            [owner, false],
            [staff, false],
            [staff, true],
          ].map(([who, all]) =>
            rpc(who, `public.invoice_history_overview(${all})`),
          ),
        );
        const binary = process.env.PORTAL_INVOICE_HTTP_PROBE;
        let history;
        let timeline;
        if (binary) {
          history = [
            first,
            next,
            await read({ filters: { search: "urgent %_!" } }),
            await read({ who: staff, all: true, day: null, limit: 80 }),
            await read({ filters: { label: "Inherited" } }),
            await read({ who: staff, all: true }),
          ];
          timeline = await rpc(
            owner,
            `(select jsonb_agg(p order by created_at,id) from public.invoice_payments(${q(late)}) p)`,
          );
          assert.equal(timeline.length, 2);
          assert.equal(timeline.filter((p) => p.voided_at).length, 1);
          await sql(
            readFileSync(
              new URL(
                "../deploy/hostinger/finance/payment-recorders.sql",
                import.meta.url,
              ),
              "utf8",
            ),
          );
          const visibleRecorders = (who) =>
            rpc(
              who,
              `(select count(*) from private.invoice_payment_recorders where payment_id=${q(timeline[0].id)})`,
            );
          assert.equal(await visibleRecorders(owner), 1);
          assert.equal(await visibleRecorders(outsider), 0);
          assert.equal(
            await rpc(
              owner,
              `(select count(*) from public.profiles where id=${q(staff)})`,
            ),
            0,
          );
          assert.equal(
            await sql(
              "select has_table_privilege('anon','private.invoice_payment_recorders','select')",
            ),
            "f",
          );
        }
        await sql(`create policy fixture_verify_session on public.invoices
          as restrictive for select to authenticated using (
            (${q(JSON.stringify(sessionClaims))}::jsonb -> (auth.jwt()->>'session_id') ->> 'sub') = auth.uid()::text
            and (${q(JSON.stringify(sessionClaims))}::jsonb -> (auth.jwt()->>'session_id') ->> 'aal') = (auth.jwt()->>'aal')
            and (auth.jwt()->>'aal') = (case when auth.uid()=${q(staff)} then 'aal2' else 'aal1' end)
          )`);
        const actual = check(
          ...cases.map(
            ({ scope, who, session_id, aal }) =>
              `${scope}:${who}:${session_id}:${aal}`,
          ),
        );
        assert.deepEqual(actual, comparable(expected));
        if (binary) {
          // Bind each test identity to its expected session and assurance.
          // An adapter that passes only the subject would silently lose rows.
          await compareInvoiceHttp({
            sessionIds: sessions,
            timeline,
            soon,
            history,
            legacy,
            late,
            binary,
            socket,
            database,
            role,
            owner,
            staff,
            outsider,
            expected: actual,
          });
        }
        console.log(
          "PASS SQLx invoice report, empty owner, denied and inactive actors, one pooled connection",
        );
      } finally {
        await sql(`drop role ${role}`);
      }
    }

    const pageBytes = Buffer.byteLength(JSON.stringify(first));
    const legacyBytes = Buffer.byteLength(JSON.stringify(legacy));
    const overviewBytes = Buffer.byteLength(JSON.stringify(overview));
    assert.ok((pageBytes + overviewBytes) * 20 < legacyBytes);
    console.log(
      `PASS scoped due order, literal filters, full exports, exact cents and labels; first page ${first.items.length} invoices / ${pageBytes} bytes plus ${overviewBytes} overview bytes versus ${legacy.length} / ${legacyBytes} bytes legacy`,
    );
  },
  upgrade ? { migrationsThrough: "20261213161000" } : undefined,
);
