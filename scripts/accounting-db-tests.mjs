/** Real PostgreSQL accounting invariants in a UUID database that the fixture
 * creates and drops; ordinary development/hosted records are never reset. */
import assert from "node:assert/strict";
import { randomUUID } from "node:crypto";
import { withTestDatabase, quoteSql as q } from "./testing/database.mjs";

await withTestDatabase("accounting", async ({ sql, actor }) => {
  const [teacher, peer, admin, manager, client, outsider, dualRole] = Array.from(
    { length: 7 },
    randomUUID,
  );
  const [org, otherOrg] = Array.from({ length: 2 }, randomUUID);
  await sql(
    `insert into auth.users(id,email) values ${[teacher, peer, admin, manager, client, outsider, dualRole].map((id) => `(${q(id)},${q(id + "@example.invalid")})`).join(",")};insert into public.user_roles(user_id,role) values(${q(teacher)},'lecturer'),(${q(peer)},'lecturer'),(${q(admin)},'admin'),(${q(manager)},'management'),(${q(client)},'client'),(${q(outsider)},'client'),(${q(dualRole)},'admin'),(${q(dualRole)},'client');insert into public.organisations(id,name) values(${q(org)},'Fictional accounting customer'),(${q(otherOrg)},'Fictional isolated customer');insert into public.client_organisation_memberships(user_id,organisation_id) values(${q(client)},${q(org)}),(${q(outsider)},${q(otherOrg)}),(${q(dualRole)},${q(org)});`,
  );
  const rpc = async (who, name, args = [], aal = "aal1") =>
    JSON.parse(
      await actor(who, `select public.${name}(${args.join(",")})`, aal),
    );
  const searchInvoices = (who, source, term = "", { before, limit = 40, aal = "aal1" } = {}) =>
    rpc(who, "accounting_invoice_search", [
      q(source), q(term), before ? q(before.created_at) : "null", before ? q(before.id) : "null", limit,
    ], aal);
  let checks = 0;
  const check = async (name, run) => {
    await run();
    checks++;
    console.log(`PASS ${name}`);
  };
  /** SQL-only file metadata isolates ACL/hash immutability; the API suite also
   * uploads actual bytes through Storage and the existing scanner. */
  async function pdf(owner, kind = "material", clean = true) {
    const [id, version, key] = Array.from({ length: 3 }, randomUUID);
    await sql(
      `insert into public.documents(id,owner_id,uploaded_by,scope,kind,original_name,mime_type,size_bytes,status,client_id) values(${q(id)},${q(owner)},${q(owner)},'personal',${q(kind)},'Fictional accounting.pdf','application/pdf',100,${q(clean ? "clean" : "quarantined")},${q(key)});insert into public.document_versions(id,document_id,uploaded_by,client_id,version,object_path,original_name,mime_type,size_bytes,sha256,status) values(${q(version)},${q(id)},${q(owner)},${q(key)},1,${q(owner + "/" + version)},'Fictional accounting.pdf','application/pdf',100,${q("c".repeat(64))},${q(clean ? "clean" : "quarantined")});update public.documents set current_version_id=${q(version)} where id=${q(id)};`,
    );
    return { id, version };
  }
  /** Explicit accepted-claim/charge fixtures retain odd-cent commercial values
   * without relying on a mutable global compensation default. */
  async function claim(currency = "AUD", organisation = org) {
    const [job, id] = Array.from({ length: 2 }, randomUUID);
    await sql(
      `insert into public.jobs(id,title,customer_name,delivery_type,status,amount,total_amount,currency,rate_unit,terms) values(${q(job)},'Fictional accounting block','Fictional accounting customer','online','filled',100.01,100.01,${q(currency)},'fixed_total','Fictional accepted terms');insert into public.job_claims(id,job_id,lecturer_id,idempotency_key,amount,total_amount,currency,rate_unit,terms,terms_version) values(${q(id)},${q(job)},${q(teacher)},${q(randomUUID())},100.01,100.01,${q(currency)},'fixed_total','Fictional accepted terms',1);insert into private.claim_revenue_ledger(claim_id,job_id,organisation_id,lecturer_id,gross_amount,gross_total_amount,platform_percent,platform_total_amount,lecturer_net_amount,lecturer_net_total_amount,currency) values(${q(id)},${q(job)},${q(organisation)},${q(teacher)},200.03,200.03,50,100.02,100.01,100.01,${q(currency)});`,
    );
    return { id, job };
  }
  const accepted = await claim(),
    foreignAccepted = await claim("AUD", otherOrg),
    euro = await claim("EUR");
  const invoice = randomUUID(),
    file = await pdf(teacher, "invoice");
  await sql(
    `insert into public.invoices(id,user_id,number,issued_on,due_on,currency,total_amount,document_version_id,client_id,status) values(${q(invoice)},${q(teacher)},'=FICTIONAL-001','2001-01-01','2001-02-01','AUD',100.01,${q(file.version)},${q(randomUUID())},'approved');insert into public.invoice_items(invoice_id,claim_id) values(${q(invoice)},${q(accepted.id)});`,
  );
  const original = await sql(
    `select to_jsonb(c)::text from public.job_claims c where id=${q(accepted.id)}`,
  );
  const ownExport = (
    who = teacher,
    source = "own",
    ids = [invoice],
    key = randomUUID(),
    aal = "aal1",
  ) =>
    rpc(
      who,
      "create_accounting_export",
      [q(source), `array[${ids.map(q).join(",")}]::uuid[]`, q(key)],
      aal,
    );
  await check(
    "Private table and fallback ACL bypass denied; own original-currency invoices only",
    async () => {
      for (const table of [
        "accounting_customer_invoices",
        "accounting_customer_items",
        "accounting_customer_payments",
        "accounting_exports",
        "accounting_operations",
      ]) {
        assert.equal(
          await sql(
            `select relrowsecurity from pg_class where oid='private.${table}'::regclass`,
          ),
          "t",
        );
        await assert.rejects(
          actor(teacher, `select * from private.${table}`),
          /permission denied/,
        );
      }
      assert.equal(
        await sql(
          "select has_function_privilege('authenticated','private.accounting_document_access_fallback(uuid)','execute')",
        ),
        "f",
      );
      assert.equal(
        await sql(
          "select has_function_privilege('anon','public.accounting_export(uuid)','execute')",
        ),
        "f",
      );
      const rows = await rpc(teacher, "accounting_invoices");
      assert.equal(rows.items[0].recorded_total, "100.01");
      assert.equal(rows.items[0].currency, "AUD");
      assert.equal(rows.items[0].tax.gross, null);
      assert.equal((await rpc(peer, "accounting_invoices")).items.length, 0);
      await assert.rejects(ownExport(peer), /42501/);
      assert.equal(
        (await ownExport(manager, "lecturer_all")).invoices[0].id,
        invoice,
      );
    },
  );
  await check("Invoice search validates its parameters and keeps own and staff scopes", async () => {
    const empty = { items: [], has_more: false };
    const own = await rpc(teacher, "accounting_invoices");
    const staff = await rpc(manager, "accounting_invoices", [q("lecturer_all")]);
    assert.deepEqual(await searchInvoices(teacher, "own"), own);
    assert.deepEqual(await searchInvoices(teacher, "own", " FICTIONAL-001 "), own);
    assert.deepEqual(await searchInvoices(manager, "lecturer_all", "=fictional"), staff);
    assert.deepEqual(await searchInvoices(teacher, "own", "Fictional accounting customer"), empty);
    assert.deepEqual(await searchInvoices(peer, "own", "FICTIONAL-001"), empty);
    await assert.rejects(searchInvoices(teacher, "lecturer_all", "FICTIONAL-001"), /42501/);
    for (const args of [
      [q("unknown"), q("")],
      [q("own"), "null"],
      [q("own"), q("x".repeat(101))],
      [q("own"), q(""), q(own.items[0].created_at)],
      [q("own"), q(""), q("infinity"), q(invoice)],
      [q("own"), q(""), "null", "null", 0],
      [q("own"), q(""), "null", "null", 101],
    ]) await assert.rejects(rpc(teacher, "accounting_invoice_search", args), /22023/);
    for (const role of ["anon", "service_role", "authenticated"]) {
      for (const schema of ["private", "public"]) {
        assert.equal(await sql(
          `select has_function_privilege(${q(role)},'${schema}.accounting_invoice_search(text,text,timestamptz,uuid,integer)','execute')`,
        ), role === "authenticated" ? "t" : "f");
      }
    }
  });
  let snapshot;
  await check(
    "Immutable exact-decimal snapshot, content deduplication and idempotent response-loss retry",
    async () => {
      const key = randomUUID();
      snapshot = await ownExport(teacher, "own", [invoice], key);
      assert.equal(snapshot.schema_version, "luminovia.accounting/1");
      assert.equal(snapshot.invoices[0].paid_total, "0.00");
      assert.equal(snapshot.invoices[0].outstanding_total, "100.01");
      assert.match(snapshot.sha256, /^[a-f0-9]{64}$/);
      assert.deepEqual(
        await ownExport(teacher, "own", [invoice], key),
        snapshot,
      );
      assert.equal((await ownExport()).id, snapshot.id);
      await assert.rejects(
        ownExport(teacher, "lecturer_all", [invoice], key),
        /42501/,
      );
      await assert.rejects(
        ownExport(teacher, "own", [invoice, invoice]),
        /22023/,
      );
      await assert.rejects(
        sql(
          `update private.accounting_exports set records='[]' where id=${q(snapshot.id)}`,
        ),
        /55000/,
      );
    },
  );
  await check(
    "Payment changes produce new export while old snapshots remain truthful and authorized",
    async () => {
      await actor(
        admin,
        `select public.record_invoice_payment(${q(invoice)},33.34,'2001-01-02T12:00:00Z','Fictional payment',${q(randomUUID())})`,
        "aal2",
      );
      const updated = await ownExport();
      assert.notEqual(updated.id, snapshot.id);
      assert.equal(updated.invoices[0].paid_total, "33.34");
      assert.equal(updated.invoices[0].outstanding_total, "66.67");
      assert.equal(
        (await rpc(teacher, "accounting_export", [q(snapshot.id)])).invoices[0]
          .paid_total,
        "0.00",
      );
      await assert.rejects(
        rpc(peer, "accounting_export", [q(snapshot.id)]),
        /42501/,
      );
    },
  );
  const customerFile = await pdf(admin),
    badFile = await pdf(admin, "material", false);
  const payload = {
    claim_ids: [accepted.id],
    number: "FICTIONAL-CUSTOMER-001",
    issued_on: "2001-01-01",
    due_on: "2001-02-01",
    currency: "AUD",
    total_amount: "200.03",
    document_version_id: customerFile.version,
    difference_reason: "",
  };
  const register = (
    p = payload,
    who = admin,
    key = randomUUID(),
    aal = "aal2",
  ) =>
    rpc(
      who,
      "register_customer_invoice",
      [q(JSON.stringify(p)) + "::jsonb", q(key)],
      aal,
    );
  let customerInvoice;
  await check(
    "External customer invoices require gross authority, authentic accepted references and clean PDF",
    async () => {
      for (const p of [
        { ...payload, total_amount: "200.001" },
        { ...payload, total_amount: "0.00" },
        { ...payload, total_amount: "250.00" },
        { ...payload, claim_ids: [accepted.id, foreignAccepted.id] },
        { ...payload, claim_ids: [accepted.id, euro.id] },
        { ...payload, document_version_id: badFile.version },
      ])
        await assert.rejects(register(p), /22023|42501/);
      await assert.rejects(register(payload, manager), /42501/);
      await assert.rejects(register(payload, client), /42501/);
      assert.equal(
        await actor(
          manager,
          `select private.can_access_document(${q(customerFile.id)})`,
          "aal2",
        ),
        "f",
      );
      const key = randomUUID();
      customerInvoice = (await register(payload, admin, key, "aal1")).id;
      assert.equal((await register(payload, admin, key)).id, customerInvoice);
      await assert.rejects(
        register({ ...payload, number: "DUPLICATE" }),
        /23505/,
      );
      assert.equal(
        await sql(
          `select kind from public.documents where id=${q(customerFile.id)}`,
        ),
        "invoice",
      );
    },
  );
  await check(
    "Registered PDF ACL precedes net-finance access, preserves ordinary files and freezes evidence",
    async () => {
      assert.equal(
        await actor(
          client,
          `select private.can_access_document(${q(customerFile.id)})`,
        ),
        "t",
      );
      assert.equal(
        await actor(
          outsider,
          `select private.can_access_document(${q(customerFile.id)})`,
        ),
        "f",
      );
      assert.equal(
        await actor(
          manager,
          `select private.can_access_document(${q(customerFile.id)})`,
          "aal2",
        ),
        "f",
      );
      assert.equal(
        await actor(
          admin,
          `select private.can_access_document(${q(customerFile.id)})`,
        ),
        "t",
      );
      assert.equal(
        await actor(
          teacher,
          `select private.can_access_document(${q(file.id)})`,
        ),
        "t",
      );
      await assert.rejects(
        sql(
          `update public.documents set original_name='Rewritten.pdf' where id=${q(customerFile.id)}`,
        ),
        /23514/,
      );
      await assert.rejects(
        sql(
          `update public.document_versions set sha256=${q("d".repeat(64))} where id=${q(customerFile.version)}`,
        ),
        /23514/,
      );
      await assert.rejects(
        sql(
          `insert into public.invoices(user_id,number,issued_on,due_on,currency,total_amount,document_version_id,client_id) values(${q(admin)},'FORBIDDEN','2001-01-01','2001-02-01','AUD',200.03,${q(customerFile.version)},${q(randomUUID())})`,
        ),
        /23514/,
      );
    },
  );
  await check(
    "Customer exports isolate organisations and redact internal accepted-charge/claim details",
    async () => {
      const exported = await ownExport(client, "customer", [customerInvoice]);
      assert.equal(exported.invoices[0].kind, "customer_invoice");
      assert.equal(exported.invoices[0].recorded_total, "200.03");
      assert.equal(exported.invoices[0].accepted_charge_total, null);
      assert.equal(exported.invoices[0].assignments[0].claim_id, null);
      assert.equal(exported.invoices[0].tax.net, null);
      assert.equal(
        (await rpc(outsider, "accounting_invoices", [q("customer")])).items
          .length,
        0,
      );
      await assert.rejects(
        ownExport(outsider, "customer", [customerInvoice]),
        /42501/,
      );
      await assert.rejects(
        ownExport(manager, "customer", [customerInvoice], randomUUID(), "aal2"),
        /42501/,
      );
    },
  );
  let payment;
  await check(
    "Customer payment retries, exact rounding, concurrency, overpayment and immutable reversal",
    async () => {
      const args = [
        q(customerInvoice),
        q("33.34"),
        q("2001-01-02T12:00:00Z"),
        q("Fictional remittance"),
        q(randomUUID()),
      ];
      payment = (
        await rpc(admin, "record_customer_invoice_payment", args, "aal2")
      ).id;
      assert.equal(
        (await rpc(admin, "record_customer_invoice_payment", args, "aal2")).id,
        payment,
      );
      const audit = (viewer) => rpc(viewer, "admin_audit_events", [
        "null", "null", q("accounting.customer_payment_recorded"), q(payment),
      ]);
      const visible = await audit(admin);
      assert.deepEqual(visible.items[0].payment, { amount: "33.34", currency: "AUD" });
      assert.ok(!JSON.stringify(visible).includes("Fictional remittance"));
      const restricted = await audit(manager);
      assert.equal(restricted.items[0].resource_id, payment);
      assert.equal(Object.hasOwn(restricted.items[0], "payment"), false);
      const calls = await Promise.allSettled(
        [1, 2].map(() =>
          rpc(
            admin,
            "record_customer_invoice_payment",
            [
              q(customerInvoice),
              q("166.69"),
              q("2001-01-03T12:00:00Z"),
              q("Fictional remaining payment"),
              q(randomUUID()),
            ],
            "aal2",
          ),
        ),
      );
      assert.equal(calls.filter((r) => r.status === "fulfilled").length, 1);
      const paid = await ownExport(
        admin,
        "customer",
        [customerInvoice],
        randomUUID(),
        "aal2",
      );
      assert.equal(paid.invoices[0].paid_total, "200.03");
      assert.equal(paid.invoices[0].outstanding_total, "0.00");
      await rpc(
        admin,
        "reverse_customer_invoice_payment",
        [
          q(customerInvoice),
          q(payment),
          q("Corrected fictional payment reference"),
          q(randomUUID()),
        ],
        "aal2",
      );
      const partial = await ownExport(
        admin,
        "customer",
        [customerInvoice],
        randomUUID(),
        "aal2",
      );
      assert.equal(partial.invoices[0].paid_total, "166.69");
      assert.equal(partial.invoices[0].outstanding_total, "33.34");
      assert.equal(partial.invoices[0].payments.length, 3);
      await assert.rejects(
        sql(
          `update private.accounting_customer_payments set amount=1 where id=${q(payment)}`,
        ),
        /55000/,
      );
      await assert.rejects(
        rpc(
          admin,
          "reverse_customer_invoice_payment",
          [
            q(customerInvoice),
            q(payment),
            q("Duplicate reversal denied"),
            q(randomUUID()),
          ],
          "aal2",
        ),
        /22023/,
      );
    },
  );
  await check(
    "Current customer membership, manager privilege and active-account status gate saved exports",
    async () => {
      const clientExport = await ownExport(client, "customer", [
        customerInvoice,
      ]);
      const managed = await ownExport(
        manager,
        "lecturer_all",
        [invoice],
        randomUUID(),
        "aal2",
      );
      await sql(
        `update public.client_organisation_memberships set removed_at=now() where user_id=${q(client)};delete from public.user_roles where user_id=${q(manager)};`,
      );
      await assert.rejects(
        rpc(client, "accounting_export", [q(clientExport.id)]),
        /42501/,
      );
      await assert.rejects(
        rpc(manager, "accounting_export", [q(managed.id)], "aal2"),
        /42501/,
      );
      await sql(
        `update public.profiles set active=false where id=${q(teacher)}`,
      );
      await assert.rejects(searchInvoices(teacher, "own", "=FICTIONAL"), /42501/);
      await assert.rejects(
        rpc(teacher, "accounting_export", [q(snapshot.id)]),
        /42501/,
      );
      assert.equal(
        await sql(
          `select to_jsonb(c)::text from public.job_claims c where id=${q(accepted.id)}`,
        ),
        original,
      );
    },
  );
  await check(
    "Company accounting uses the current company and safe projection for a dual-role account",
    async () => {
      const ownClaim = await claim();
      const ownFile = await pdf(admin);
      const foreignFile = await pdf(admin);
      const difference = "Fictional one-cent invoice adjustment";
      const own = (await register({
        ...payload,
        claim_ids: [ownClaim.id],
        number: "FICTIONAL-COMPANY-SCOPED",
        total_amount: "200.04",
        difference_reason: difference,
        document_version_id: ownFile.version,
      })).id;
      const foreign = (await register({
        ...payload,
        claim_ids: [foreignAccepted.id],
        number: "FICTIONAL-COMPANY-FOREIGN",
        document_version_id: foreignFile.version,
      })).id;
      const read = (name, args) => rpc(dualRole, name, args, "aal2");
      const safe = (invoice) => {
        assert.equal(invoice.organisation_id, org);
        assert.equal(invoice.accepted_charge_total, null);
        assert.equal(invoice.difference_reason, null);
        assert.equal(invoice.assignments[0].claim_id, null);
      };
      const company = await read("accounting_invoices", [q("company")]);
      assert.deepEqual(new Set(company.items.map(({ id }) => id)), new Set([own, customerInvoice]));
      company.items.forEach(safe);
      const staff = await read("accounting_invoices", [q("customer")]);
      assert.ok(staff.items.some(({ id }) => id === foreign));
      const staffInvoice = staff.items.find(({ id }) => id === own);
      assert.equal(staffInvoice.accepted_charge_total, "200.03");
      assert.equal(staffInvoice.difference_reason, difference);
      assert.equal(staffInvoice.assignments[0].claim_id, ownClaim.id);
      assert.deepEqual(await searchInvoices(dualRole, "company", " FICTIONAL ACCOUNTING CUSTOMER ", { aal: "aal2" }), company);
      assert.deepEqual(await searchInvoices(dualRole, "company", "company-foreign", { aal: "aal2" }), { items: [], has_more: false });
      assert.deepEqual(await searchInvoices(dualRole, "customer", "ISOLATED CUSTOMER", { aal: "aal2" }), {
        items: staff.items.filter(({ id }) => id === foreign),
        has_more: false,
      });
      const outsiderSearch = await searchInvoices(outsider, "company", "COMPANY-FOREIGN");
      assert.deepEqual(outsiderSearch.items.map(({ id }) => id), [foreign]);
      assert.equal(outsiderSearch.items[0].accepted_charge_total, null);
      assert.deepEqual(
        (await rpc(admin, "accounting_invoices", [q("company")], "aal2")).items,
        [],
      );

      const exportFor = (source, ids, key = randomUUID()) =>
        ownExport(dualRole, source, ids, key, "aal2");
      const key = randomUUID();
      const snapshot = await exportFor("company", [own], key);
      assert.equal(snapshot.schema_version, "luminovia.accounting/1");
      assert.equal(snapshot.source, "customer");
      safe(snapshot.invoices[0]);
      assert.deepEqual(await exportFor("company", [own], key), snapshot);
      assert.deepEqual(await read("accounting_export", [q(snapshot.id)]), snapshot);
      await assert.rejects(exportFor("customer", [own], key), /22023/);
      await assert.rejects(exportFor("company", [own, foreign]), /42501/);
      const platform = await exportFor("customer", [own, foreign]);
      assert.ok(platform.invoices.some(({ id }) => id === foreign));

      // Compare the narrow company view and the staff journal after two native
      // writes. The exact history must agree with the balance in the same read.
      const payment = await read("record_customer_invoice_payment", [
        q(own), q("33.34"), q("2001-02-04T12:00Z"),
        q("Fictional bank receipt"), q(randomUUID()),
      ]);
      const booked = await read("accounting_customer_settlement", [q(own)]);
      assert.equal(booked.invoice_number, staffInvoice.number);
      assert.deepEqual(booked.invoice_pdf, {
        document_id: staffInvoice.document_id,
        document_version_id: staffInvoice.document_version_id,
      });
      assert.equal(booked.received_total, "33.34");
      assert.deepEqual(booked.payments.map(({ id }) => id), [payment.id]);
      const reversal = await read("reverse_customer_invoice_payment", [
        q(own), q(payment.id), q("Fictional correction reason"), q(randomUUID()),
      ]);
      const scopedSettlement = await read("accounting_company_settlement", [q(own)]);
      assert.equal(scopedSettlement.original_total, "200.04");
      assert.equal(scopedSettlement.can_manage, false);
      assert.equal(scopedSettlement.credit_applications, null);
      assert.equal(scopedSettlement.refunds, null);
      assert.equal(Object.hasOwn(scopedSettlement, "payments"), false);
      assert.equal(Object.hasOwn(scopedSettlement, "invoice_number"), false);
      assert.equal(Object.hasOwn(scopedSettlement, "invoice_pdf"), false);
      await assert.rejects(
        rpc(client, "accounting_customer_settlement", [q(own)]),
        /42501/,
      );
      const activeCompanyContact = await rpc(
        outsider, "accounting_customer_settlement", [q(foreign)],
      );
      assert.equal(activeCompanyContact.can_manage, false);
      assert.equal(Object.hasOwn(activeCompanyContact, "payments"), false);
      assert.equal(Object.hasOwn(activeCompanyContact, "invoice_pdf"), false);
      const staffSettlement = await read("accounting_customer_settlement", [q(own)]);
      assert.equal(staffSettlement.original_total, scopedSettlement.original_total);
      assert.equal(staffSettlement.can_manage, true);
      assert.deepEqual(staffSettlement.credit_applications, []);
      assert.deepEqual(staffSettlement.refunds, []);
      assert.equal(staffSettlement.received_total, "0.00");
      assert.equal(scopedSettlement.received_total, "0.00");
      assert.deepEqual(
        staffSettlement.payments.map(({ id, amount, reference, reverses_id }) => ({
          id, amount, reference, reverses_id,
        })),
        [
          { id: payment.id, amount: "33.34", reference: "Fictional bank receipt", reverses_id: null },
          { id: reversal.id, amount: "33.34", reference: "Fictional correction reason", reverses_id: payment.id },
        ],
      );
      assert.deepEqual((await read("accounting_customer_settlement", [q(foreign)])).payments, []);
      await assert.rejects(read("accounting_company_settlement", [q(foreign)]), /42501/);

      await sql(`update public.client_organisation_memberships set removed_at=now() where user_id=${q(dualRole)} and organisation_id=${q(org)}`);
      assert.deepEqual((await read("accounting_invoices", [q("company")])).items, []);
      assert.deepEqual(await searchInvoices(dualRole, "company", "accounting customer", { aal: "aal2" }), { items: [], has_more: false });
      await assert.rejects(exportFor("company", [own], key), /42501/);
      await assert.rejects(read("accounting_export", [q(snapshot.id)]), /42501/);
      await assert.rejects(read("accounting_company_settlement", [q(own)]), /42501/);
      assert.deepEqual(await read("accounting_export", [q(platform.id)]), platform);
      assert.deepEqual(await read("accounting_customer_settlement", [q(own)]), staffSettlement);
    },
  );
  await check(
    "A narrower later client role cannot retrieve an earlier gross-finance export",
    async () => {
      const gross = await ownExport(
        admin,
        "customer",
        [customerInvoice],
        randomUUID(),
        "aal2",
      );
      await sql(
        `delete from public.user_roles where user_id=${q(admin)};insert into public.user_roles(user_id,role) values(${q(admin)},'client');insert into public.client_organisation_memberships(user_id,organisation_id) values(${q(admin)},${q(org)});`,
      );
      await assert.rejects(
        rpc(admin, "accounting_export", [q(gross.id)]),
        /42501/,
      );
      const redacted = await ownExport(admin, "customer", [customerInvoice]);
      assert.equal(redacted.invoices[0].accepted_charge_total, null);
      assert.equal(redacted.invoices[0].assignments[0].claim_id, null);
    },
  );
  await check(
    "Malformed historical invoice evidence fails on the server before minting an export",
    async () => {
      await sql(
        `update public.profiles set active=true where id=${q(teacher)}`,
      );
      const broken = await pdf(teacher, "invoice"),
        id = randomUUID();
      await sql(
        `update public.document_versions set sha256=null where id=${q(broken.version)};insert into public.invoices(id,user_id,number,issued_on,due_on,currency,total_amount,document_version_id,client_id) values(${q(id)},${q(teacher)},'FICTIONAL-BROKEN','2001-01-01','2001-02-01','AUD',1,${q(broken.version)},${q(randomUUID())});`,
      );
      await assert.rejects(ownExport(teacher, "own", [id]), /22023/);
    },
  );
  await check(
    "Staff agreement search is bounded, literal, permission-scoped and keeps the legacy projection",
    async () => {
      // A deliberately tied acceptance timestamp proves that the UUID cursor
      // reaches every matching row exactly once, including deep in the ledger.
      const fullyReleased = await claim("EUR");
      await sql(`
        insert into private.emergency_assignment_days(job_id,source_claim_id,teaching_date,released_count,released_gross)
        values (${q(accepted.job)},${q(fullyReleased.id)},'2040-04-04',1,200.03),
          (${q(foreignAccepted.job)},${q(euro.id)},'2040-04-04',1,75.03);
        insert into public.user_roles(user_id,role) values(${q(manager)},'management');
        with fixture as materialized (
          select n, gen_random_uuid() job, gen_random_uuid() claim, gen_random_uuid() request
          from generate_series(1,1200) n
        ), jobs as (
          insert into public.jobs(id,title,customer_name,delivery_type,status,amount,total_amount,currency,rate_unit,terms)
          select job,
            case when n=1200 then 'Fictional 100% complete_!' else 'Fictional high-volume agreement ' || n end,
            'Fictional bulk company','online','filled',100.01,100.01,'AUD','fixed_total','Fictional accepted terms'
          from fixture returning id
        ), claims as (
          insert into public.job_claims(id,job_id,lecturer_id,idempotency_key,amount,total_amount,currency,rate_unit,terms,terms_version)
          select fixture.claim,jobs.id,${q(teacher)},fixture.request,100.01,100.01,'AUD','fixed_total','Fictional terms',1
          from fixture join jobs on jobs.id=fixture.job returning id,job_id
        )
        insert into private.claim_revenue_ledger(claim_id,job_id,organisation_id,lecturer_id,gross_amount,gross_total_amount,platform_percent,platform_total_amount,lecturer_net_amount,lecturer_net_total_amount,currency,accepted_at)
        select id,job_id,${q(org)},${q(teacher)},200.03,200.03,50,100.02,100.01,100.01,'AUD','2040-04-04T10:00Z'
        from claims;
      `);
      const endpoint = "accounting_customer_claims_page";
      const list = (search = "", at = "null", id = "null", limit = 40) =>
        rpc(dualRole, endpoint, [q(search), at, id, limit]);
      const first = await list();
      assert.equal(first.items.length, 40);
      assert.equal(first.has_more, true);
      const old = await rpc(dualRole, "accounting_customer_claims");
      assert.ok(old.length >= 1200);
      assert.equal(old.some(({ claim_id }) => claim_id === accepted.id), false);
      const oldById = new Map(old.map((entry) => [entry.claim_id, entry]));
      for (const { accepted_at, ...legacyShape } of first.items) {
        assert.match(accepted_at, /^2040-04-04T10:00:00/);
        assert.deepEqual(oldById.get(legacyShape.claim_id), legacyShape);
      }
      const fixtureIds = [];
      for (let cursor = null; ;) {
        const page = await list(
          " HIGH-VOLUME AGREEMENT ",
          cursor ? q(cursor.accepted_at) : "null",
          cursor ? q(cursor.claim_id) : "null",
          80,
        );
        assert.ok(page.items.length <= 80);
        fixtureIds.push(...page.items.map(({ claim_id }) => claim_id));
        if (!page.has_more) break;
        cursor = page.items.at(-1);
      }
      assert.equal(fixtureIds.length, 1199);
      assert.equal(new Set(fixtureIds).size, 1199);
      assert.deepEqual(fixtureIds, [...fixtureIds].sort().reverse());
      assert.equal((await list("100% COMPLETE_!")).items.length, 1);
      assert.equal((await list("%_!")).items.length, 0);
      assert.ok((await list("Fictional accounting customer")).items.length > 0);
      const older = await list("accounting block");
      assert.ok(older.items.every(({ claim_id }) => claim_id !== fullyReleased.id));
      assert.equal(older.items.find(({ claim_id }) => claim_id === euro.id).accepted_charge, "200.03");
      for (const who of [teacher, manager, outsider])
        await assert.rejects(rpc(who, endpoint), /42501/);
      await assert.rejects(list("a".repeat(101)), /22023/);
      await assert.rejects(list("", q(first.items[0].accepted_at)), /22023/);
      await assert.rejects(list("", q("infinity"), q(first.items[0].claim_id)), /22023/);
      await assert.rejects(list("", "null", "null", 81), /22023/);
      assert.equal(
        await sql(`select has_function_privilege('anon','public.${endpoint}(text,timestamptz,uuid,integer)','execute')`),
        "f",
      );
      const pageBytes = Buffer.byteLength(JSON.stringify(first));
      const legacyBytes = Buffer.byteLength(JSON.stringify(old));
      assert.ok(pageBytes * 20 < legacyBytes);
      console.log(`Fixture payload: ${first.items.length} agreements / ${pageBytes} bytes paged versus ${old.length} / ${legacyBytes} bytes legacy`);
    },
  );
  await check("Invoice search reaches older literal matches and preserves full-precision page boundaries", async () => {
    const target = randomUUID();
    const peerFile = await pdf(peer, "invoice");
    const tiedAt = "2042-06-05T08:30:00.123456Z";
    const olderAt = "2042-06-05T08:30:00.123455Z";
    await sql(`
      insert into public.invoices(id,user_id,number,issued_on,due_on,currency,total_amount,document_version_id,client_id,created_at)
      select ('64000000-0000-4000-8000-' || lpad(n::text,12,'0'))::uuid,${q(teacher)},
        'Fictional high-volume invoice ' || n,'2001-01-01','2001-02-01','AUD',100.01,${q(file.version)},gen_random_uuid(),${q(tiedAt)}
      from generate_series(1,1200) n;
      insert into public.invoices(id,user_id,number,issued_on,due_on,currency,total_amount,document_version_id,client_id,created_at)
      values (${q(target)},${q(teacher)},'Fictional 100% complete_! target','2001-01-01','2001-02-01','AUD',100.01,${q(file.version)},gen_random_uuid(),${q(olderAt)}),
        (gen_random_uuid(),${q(peer)},'Fictional 100% complete_! target','2001-01-01','2001-02-01','AUD',100.01,${q(peerFile.version)},gen_random_uuid(),${q(tiedAt)});
    `);
    const start = performance.now();
    const old = await rpc(teacher, "accounting_invoices");
    const legacyElapsed = performance.now() - start;
    const searchStart = performance.now();
    const exact = await searchInvoices(teacher, "own", " 100% COMPLETE_! ");
    const searchElapsed = performance.now() - searchStart;
    assert.ok(old.items.every(({ id }) => id !== target));
    assert.equal(old.items.length, 40);
    assert.equal(old.has_more, true);
    assert.deepEqual(exact.items.map(({ id }) => id), [target]);
    assert.equal(exact.has_more, false);
    assert.deepEqual(await searchInvoices(teacher, "own", "%_!"), { items: [], has_more: false });
    assert.deepEqual(await searchInvoices(teacher, "own"), old);
    const first = await searchInvoices(teacher, "own", "high-volume invoice", { limit: 100 });
    const next = await searchInvoices(teacher, "own", "high-volume invoice", { before: first.items.at(-1), limit: 100 });
    for (const [page, high] of [[first, 1200], [next, 1100]]) {
      assert.equal(page.has_more, true);
      assert.deepEqual(page.items.map(({ id }) => Number(id.slice(-12))), Array.from({ length: 100 }, (_, i) => high - i));
      assert.ok(page.items.every(({ created_at }) => /^2042-06-05T08:30:00\.123456/.test(created_at)));
    }
    const older = await searchInvoices(teacher, "own", "", {
      before: { created_at: first.items[0].created_at, id: "64000000-0000-4000-8000-000000000001" },
      limit: 1,
    });
    assert.deepEqual(older.items, exact.items);
    assert.equal(older.has_more, true);
    const legacyBytes = Buffer.byteLength(JSON.stringify(old));
    const searchBytes = Buffer.byteLength(JSON.stringify(exact));
    assert.ok(searchBytes * 20 < legacyBytes);
    console.log(`Fixture invoice page: ${old.items.length}/1201 own fixture rows, ${legacyBytes} bytes in ${legacyElapsed.toFixed(1)} ms unfiltered, exact older search ${searchBytes} bytes in ${searchElapsed.toFixed(1)} ms`);
  });
  await check("An unreadable sentinel does not affect a page but still fails when selected", async () => {
    const badEvidence = await pdf(teacher, "invoice");
    const good = randomUUID();
    await sql(`
      update public.document_versions set sha256=null where id=${q(badEvidence.version)};
      insert into public.invoices(id,user_id,number,issued_on,due_on,currency,total_amount,document_version_id,client_id,created_at)
      values (${q(good)},${q(teacher)},'Fictional sentinel first','2001-01-01','2001-02-01','AUD',100.01,${q(file.version)},gen_random_uuid(),'2045-01-01T10:00:00.000002Z'),
        (gen_random_uuid(),${q(teacher)},'Fictional sentinel bad','2001-01-01','2001-02-01','AUD',100.01,${q(badEvidence.version)},gen_random_uuid(),'2045-01-01T10:00:00.000001Z');
    `);
    const first = await searchInvoices(teacher, "own", "fictional sentinel", { limit: 1 });
    assert.deepEqual(first.items.map(({ id }) => id), [good]);
    assert.equal(first.has_more, true);
    assert.deepEqual(await rpc(teacher, "accounting_invoices", [q("own"), "null", "null", 1]), first);
    await assert.rejects(searchInvoices(teacher, "own", "fictional sentinel", { before: first.items[0], limit: 1 }), /22023/);
  });
  console.log(`PASS ${checks} real accounting PostgreSQL groups`);
});
