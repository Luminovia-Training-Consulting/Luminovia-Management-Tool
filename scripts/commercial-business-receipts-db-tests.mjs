import assert from "node:assert/strict";
import { createHash, randomUUID } from "node:crypto";
import { quoteSql as q, withTestDatabase } from "./testing/database.mjs";

import { takeoverLecturerFixtures } from "./testing/takeover-fixtures.mjs";

await withTestDatabase(
  "commercial_business_receipts",
  async ({ sql, actor }) => {
    const [finance, secondFinance, teacher, customer, org] = Array.from(
      { length: 5 },
      randomUUID,
    );
    const accounts = [
      [finance, "admin"],
      [secondFinance, "admin"],
      [teacher, "lecturer"],
      [customer, "client"],
    ];
    await sql(`
    insert into auth.users(id,email) values ${accounts.map(([id]) => `(${q(id)},${q(id + "@example.invalid")})`).join(",")};
    insert into public.user_roles(user_id,role) values ${accounts.map(([id, role]) => `(${q(id)},${q(role)})`).join(",")};
    insert into public.organisations(id,name) values(${q(org)},'Fictional settlement customer');
    insert into public.client_organisation_memberships(user_id,organisation_id) values (${q(customer)},${q(org)});
  `);
    async function rpc(who, name, args = [], zone = "UTC") {
      return JSON.parse(
        await actor(
          who,
          `set local timezone=${q(zone)}; select to_jsonb(public.${name}(${args.join(",")}))`,
        ),
      );
    }
    async function pdf(owner) {
      const document = randomUUID(),
        version = randomUUID(),
        key = randomUUID();
      const sha = createHash("sha256").update(document).digest("hex");
      await sql(`
      insert into public.documents(id,owner_id,uploaded_by,scope,kind,original_name,mime_type,size_bytes,status,client_id)
        values(${q(document)},${q(owner)},${q(owner)},'personal','material','Fictional evidence.pdf','application/pdf',100,'clean',${q(key)});
      insert into public.document_versions(id,document_id,uploaded_by,client_id,version,object_path,original_name,mime_type,size_bytes,sha256,status)
        values(${q(version)},${q(document)},${q(owner)},${q(key)},1,${q(owner + "/" + version)},'Fictional evidence.pdf','application/pdf',100,${q(sha)},'clean');
      update public.documents set current_version_id=${q(version)} where id=${q(document)};
    `);
      return version;
    }
    const successor = randomUUID();
    await sql(`insert into auth.users(id,email) values(${q(successor)},'successor@example.invalid');
    insert into public.user_roles(user_id,role) values(${q(successor)},'lecturer')`);
    await takeoverLecturerFixtures(sql, [teacher, successor]);
    await rpc(finance, "configure_compensation_policy", ["50", "75", "0"]);
    const start = new Date(Date.now() + 21 * 86400000);
    const end = new Date(start.getTime() + 3600000);
    const draft = {
      title: "Fictional 1-block original order",
      description: "Fictional delivery",
      delivery_type: "online",
      location: "",
      time_zone: "Europe/Berlin",
      gross_amount: 100,
      gross_total_amount: 100,
      currency: "EUR",
      rate_unit: "fixed_total",
      requires_contract: false,
      terms: "Fictional accepted terms",
      sessions: [
        { starts_at: start.toISOString(), ends_at: end.toISOString() },
      ],
      topic_ids: [],
    };
    const createJob = (payload, key = randomUUID()) =>
      rpc(finance, "create_commission_job", [
        q(org),
        q(JSON.stringify(payload)),
        "null",
        q(key),
      ]);
    const offerFor = async (who, job) => {
      const offer = (await rpc(who, "job_offers")).find(
        (row) => row.id === job,
      );
      assert.ok(offer);
      return offer;
    };
    const claim = async (who, job) => {
      const offer = await offerFor(who, job);
      const result = await rpc(who, "claim_job", [
        q(job),
        q(randomUUID()),
        String(offer.terms_version),
      ]);
      assert.equal(result.status, "confirmed");
      return result.claim_id;
    };
    const cancel = (claimId) =>
      rpc(finance, "cancel_job_assignment", [
        q(claimId),
        q("Fictional staffing change before delivery"),
        q(randomUUID()),
      ]);
    const invoiceArgs = async (claimIds, number) => {
      const evidence = await pdf(finance);
      return [
        q(
          JSON.stringify({
            claim_ids: claimIds,
            number,
            issued_on: "2020-02-01",
            due_on: "2020-03-01",
            currency: "EUR",
            total_amount: "100.00",
            document_version_id: evidence,
            difference_reason:
              claimIds.length === 1 ? "" : "Fictional grouped invoice",
          }),
        ),
        q(randomUUID()),
      ];
    };

    const jobKey = randomUUID();
    const job = await createJob(draft, jobKey);
    const firstClaim = await claim(teacher, job);
    assert.equal(await createJob(draft, jobKey), job);
    assert.equal(
      await sql(`select status from public.jobs where id=${q(job)}`),
      "filled",
    );
    await assert.rejects(
      createJob({ ...draft, title: "Different order" }, jobKey),
      /22023/,
    );
    const invoiceInput = await invoiceArgs([firstClaim], "Fictional INV-One");
    const invoice = await rpc(
      finance,
      "register_customer_invoice",
      invoiceInput,
    );
    assert.equal(await cancel(firstClaim), firstClaim);
    const replacement = await claim(successor, job);
    assert.deepEqual(
      await rpc(finance, "register_customer_invoice", invoiceInput),
      invoice,
    );
    assert.ok(
      !(await rpc(finance, "accounting_customer_claims")).some(
        (row) => row.claim_id === replacement,
      ),
    );
    const candidates = await rpc(
      finance,
      "accounting_customer_claims_page",
      [q(draft.title)],
    );
    assert.deepEqual(candidates.items, []);
    await assert.rejects(
      rpc(
        finance,
        "register_customer_invoice",
        await invoiceArgs([replacement], "Fictional INV-Two"),
      ),
      /PT409.*customer_staffing_already_billed/,
    );
    assert.equal(
      await sql(`select count(*) || '|' || sum(invoice.total_amount)
    from private.accounting_customer_items item
    join private.claim_revenue_ledger accepted on accepted.claim_id = item.claim_id
    join private.accounting_customer_invoices invoice on invoice.id=item.invoice_id
    where accepted.job_id=${q(job)}`),
      "1|100.00",
    );
    console.log(
      "PASS Job creation and the original invoice retain their receipts through a staffing change",
    );

    const secondJob = await createJob({
      ...draft,
      title: "Fictional outstanding customer order",
    });
    const previous = await claim(teacher, secondJob);
    await cancel(previous);
    await cancel(replacement);
    const secondReplacement = await claim(successor, secondJob);
    await assert.rejects(
      rpc(
        finance,
        "register_customer_invoice",
        await invoiceArgs(
          [previous, secondReplacement],
          "Fictional Single Position",
        ),
      ),
      /PT409.*customer_staffing_already_billed/,
    );
    await rpc(
      finance,
      "register_customer_invoice",
      await invoiceArgs(
        [secondReplacement],
        "Fictional Different Customer Order",
      ),
    );
    await assert.rejects(
      rpc(
        finance,
        "register_customer_invoice",
        await invoiceArgs([previous], "Fictional Legacy Allocation"),
      ),
      /PT409.*customer_staffing_already_billed/,
    );
    console.log(
      "PASS Reverse-order and combined customer invoice attempts keep one billed position",
    );

    const amount = "30.00",
      paidAt = "2020-02-03T08:30:00Z",
      reference = "Bank T-103";
    const paymentInput = [
      q(invoice.id),
      q(amount),
      q(paidAt),
      q(reference),
      q(randomUUID()),
    ];
    const receipt = await rpc(
      finance,
      "record_customer_invoice_payment",
      paymentInput,
    );
    await assert.rejects(
      rpc(secondFinance, "record_customer_invoice_payment", [
        ...paymentInput.slice(0, 3),
        q(" BANK t-103 "),
        q(randomUUID()),
      ]),
      /PT409.*payment_already_recorded/,
    );
    assert.deepEqual(
      await rpc(
        finance,
        "record_customer_invoice_payment",
        paymentInput,
        "Australia/Brisbane",
      ),
      receipt,
    );
    const legacyKey = randomUUID();
    await sql(`insert into private.accounting_operations(actor_id,request_id,payload,result)
    values(${q(finance)},${q(legacyKey)},${q(
      JSON.stringify({
        action: "customer_payment",
        invoice_id: invoice.id,
        amount,
        paid_at: "2020-02-03T18:30:00+10:00",
        reference,
        reverses_id: null,
      }),
    )}::jsonb,${q(JSON.stringify(receipt))}::jsonb)`);
    assert.deepEqual(
      await rpc(finance, "record_customer_invoice_payment", [
        ...paymentInput.slice(0, 4),
        q(legacyKey),
      ]),
      receipt,
    );
    assert.equal(
      await sql(
        `select count(*) from private.accounting_customer_payments where invoice_id=${q(invoice.id)}`,
      ),
      "1",
    );
    await rpc(finance, "reverse_customer_invoice_payment", [
      q(invoice.id),
      q(receipt.id),
      q("Reviewed bank correction"),
      q(randomUUID()),
    ]);
    assert.notDeepEqual(
      await rpc(secondFinance, "record_customer_invoice_payment", [
        ...paymentInput.slice(0, 4),
        q(randomUUID()),
      ]),
      receipt,
    );
    console.log(
      "PASS Ordinary payment duplicates are rejected while exact and corrected receipts remain available",
    );

    const laterStart = new Date(start.getTime() + 86400000);
    const unitJob = await createJob({
      ...draft,
      title: "Fictional two-unit course",
      rate_unit: "per_teaching_unit",
      gross_total_amount: 200,
      sessions: [
        {
          starts_at: laterStart.toISOString(),
          ends_at: new Date(laterStart.getTime() + 5400000).toISOString(),
        },
      ],
    });
    for (const [teacherId, daily] of [
      [teacher, 150],
      [successor, 160],
    ]) {
      const settings = await rpc(finance, "lecturer_compensation", [
        q(teacherId),
      ]);
      await rpc(finance, "save_lecturer_compensation", [
        q(teacherId),
        q("daily"),
        "50",
        String(daily),
        q("EUR"),
        String(settings.version),
      ]);
      const offer = await offerFor(teacherId, unitJob);
      assert.deepEqual(
        [offer.rate_unit, offer.amount, offer.total_amount],
        ["per_teaching_unit", daily / 2, daily],
      );
    }
    const accepted = await claim(teacher, unitJob);
    assert.deepEqual(
      JSON.parse(
        await sql(`select jsonb_build_array(rate_unit,amount,total_amount)
    from public.job_claims where id=${q(accepted)}`),
      ),
      ["per_teaching_unit", 75, 150],
    );
    console.log(
      "PASS A daily quote uses two agreed teaching units for a 90-minute block",
    );

    const { requires_contract, terms, ...requestData } = draft;
    const brief = {
      teaching_units: 1,
      unit_minutes: 45,
      instructions: "Fictional preparation",
    };
    const requestId = randomUUID();
    const requestArgs = (payload, key = requestId) => [
      q(org),
      q(JSON.stringify(payload)),
      q(key),
      q(JSON.stringify(brief)),
    ];
    const submit = (payload, key, zone) =>
      rpc(
        customer,
        "create_client_request_with_brief",
        requestArgs(payload, key),
        zone,
      );
    const request = await submit(requestData, requestId, "Australia/Brisbane");
    assert.equal(await submit(requestData, requestId, "UTC"), request);
    const changes = {
      ...requestData,
      sessions: [
        {
          ...requestData.sessions[0],
          starts_at: new Date(start.getTime() + 1000).toISOString(),
        },
      ],
    };
    await assert.rejects(
      submit(changes, requestId, "UTC"),
      /22023.*idempotency conflict/,
    );
    const noOffset = {
      ...requestData,
      sessions: [
        {
          ...requestData.sessions[0],
          starts_at: start.toISOString().slice(0, -1),
        },
      ],
    };
    await assert.rejects(
      submit(noOffset, randomUUID(), "UTC"),
      /22023.*explicit session time offset/,
    );

    const legacyRequest = randomUUID();
    const legacyRequestKey = randomUUID();
    const legacyPayload = {
      ...requestData,
      title: "Fictional retained customer request",
      sessions: [
        {
          starts_at: "2020-03-02T18:00:00+10:00",
          ends_at: "2020-03-02T19:00:00+10:00",
        },
      ],
    };
    await sql(`insert into private.client_course_requests(id, organisation_id, requested_by, client_id, payload)
    values(${q(legacyRequest)},${q(org)},${q(customer)},${q(legacyRequestKey)},${q(JSON.stringify(legacyPayload))}::jsonb)`);
    const retryLegacy = (sessions) =>
      rpc(customer, "create_client_request", [
        q(org),
        q(JSON.stringify({ ...legacyPayload, sessions })),
        q(legacyRequestKey),
      ]);
    assert.equal(
      await retryLegacy([
        {
          starts_at: "2020-03-02T08:00:00Z",
          ends_at: "2020-03-02T09:00:00Z",
        },
      ]),
      legacyRequest,
    );
    assert.equal(
      await retryLegacy([
        {
          starts_at: "2020-03-02T18:00:00",
          ends_at: "2020-03-02T19:00:00",
        },
      ]),
      legacyRequest,
    );

    const publication = [
      q(request),
      "null",
      q(terms),
      String(requires_contract),
      q(new Date(start.getTime() - 3600000).toISOString()),
    ];
    await assert.rejects(
      rpc(finance, "publish_client_request", [
        ...publication.slice(0, 4),
        q(end.toISOString()),
      ]),
      /22023.*Deadline must precede/,
    );
    const publishedJob = await rpc(
      finance,
      "publish_client_request",
      publication,
    );
    const revision = await sql(
      `select lifecycle_version from public.jobs where id=${q(publishedJob)}`,
    );
    await rpc(finance, "manage_job_offer", [
      q(publishedJob),
      q("edit"),
      revision,
      q(randomUUID()),
      q(JSON.stringify({ terms: "Fictional updated terms" })),
    ]);
    assert.equal(
      await rpc(
        finance,
        "publish_client_request",
        publication,
        "Australia/Brisbane",
      ),
      publishedJob,
    );
    await assert.rejects(
      rpc(finance, "publish_client_request", [
        publication[0],
        "25",
        ...publication.slice(2),
      ]),
      /22023.*Publication idempotency conflict/,
    );
    assert.equal(
      await sql(
        `select count(*) from private.client_request_revisions where request_id=${q(request)} and event='published'`,
      ),
      "1",
    );
    console.log(
      "PASS Customer request instants and original publication options survive exact retries",
    );
  },
);
