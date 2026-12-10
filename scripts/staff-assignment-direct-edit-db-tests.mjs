/** Verify direct staff edits over real, disposable SQL claims and retained evidence. */
import assert from "node:assert/strict";
import { randomUUID } from "node:crypto";
import { quoteSql as q, withTestDatabase } from "./testing/database.mjs";
import { takeoverLecturerFixtures } from "./testing/takeover-fixtures.mjs";

await withTestDatabase(
  "staff_assignment_direct_edit",
  async ({ sql, actor }) => {
    const [admin, manager, teacher, organisation, topic] = Array.from(
      { length: 5 },
      randomUUID,
    );
    const roles = [
      [admin, "admin"],
      [manager, "management"],
      [teacher, "lecturer"],
    ];
    await sql(`insert into auth.users(id,email,email_confirmed_at)
    values ${roles.map(([id]) => `(${q(id)},${q(id + "@example.invalid")},now())`).join(",")};
    insert into public.user_roles(user_id,role)
    values ${roles.map(([id, role]) => `(${q(id)},${q(role)})`).join(",")};
    insert into public.organisations(id,name) values(${q(organisation)},'Fictional direct-edit academy');
    insert into public.topics(id,label_de,label_en,kind) values(${q(topic)},'Fiktives Thema','Fictional topic','topic')`);
    await takeoverLecturerFixtures(sql, [teacher]);

    const json = (value) => q(JSON.stringify(value));
    const rpc = (who, name, args) =>
      actor(who, `select to_jsonb(public.${name}(${args.join(",")}))`).then(
        JSON.parse,
      );
    const snapshot = (who, job) =>
      rpc(who, "job_direct_edit_snapshot", [q(job)]);
    const apply = (who, job, version, values, key = randomUUID()) =>
      rpc(who, "apply_job_direct_edit", [
        q(job),
        version,
        q(key),
        json(values),
        q("Fictional approved operational change"),
      ]);
    const interval = (day, offset = 0) => {
      const start = new Date(Date.UTC(2041, 0, day, 9 + offset));
      return {
        starts_at: start.toISOString(),
        ends_at: new Date(start.getTime() + 3600000).toISOString(),
      };
    };
    const draft = {
      title: "Fictional teaching assignment",
      customer_name: "Fictional academy",
      description: "Fictional teaching details",
      location: "Fictional classroom",
      delivery_type: "onsite",
      time_zone: "Europe/Berlin",
      status: "draft",
      amount: 100,
      total_amount: 100,
      currency: "AUD",
      rate_unit: "fixed_total",
      terms: "Original terms",
      requires_contract: false,
      topic_ids: [],
    };
    const accept = async (job) => {
      const terms = await actor(
        teacher,
        `select item->>'terms_version'
      from jsonb_array_elements(public.job_offers()) item where item->>'id'=${q(job)}`,
      );
      assert.ok(terms);
      const claim = await rpc(teacher, "claim_job", [
        q(job),
        q(randomUUID()),
        terms,
      ]);
      assert.equal(claim.status, "confirmed");
      return claim.claim_id;
    };

    const vacant = await rpc(admin, "create_job", [
      json({ ...draft, sessions: [interval(10)] }),
    ]);
    const vacantBefore = await snapshot(admin, vacant);
    assert.equal(vacantBefore.assignment_id, null);
    const vacantValues = {
      title: "Fictional edited offer",
      description: "Revised fictional description",
      terms: "Updated prospective terms",
      topic_ids: [topic],
      requires_contract: true,
      amount: 120,
      status: "published",
    };
    const vacantKey = randomUUID();
    const vacantReceipt = await apply(
      admin,
      vacant,
      vacantBefore.version,
      vacantValues,
      vacantKey,
    );
    assert.ok(vacantReceipt.version > vacantBefore.version);
    assert.deepEqual(
      await apply(admin, vacant, vacantBefore.version, vacantValues, vacantKey),
      vacantReceipt,
    );
    assert.equal(
      await sql(`select octet_length(request_digest)
    from private.job_direct_edit_receipts
    where actor_id=${q(admin)} and request_id=${q(vacantKey)}`),
      "32",
    );
    assert.equal(
      await sql(`select private.deletion_selector(
      private.deletion_scope('account',${q(admin)}),'private.job_direct_edit_receipts')`),
      `(x.actor_id='${admin}'::uuid)`,
    );
    const updatedVacant = await snapshot(admin, vacant);
    assert.equal(updatedVacant.fields.total_amount, 120);
    for (const [field, value] of Object.entries(vacantValues))
      assert.deepEqual(updatedVacant.fields[field], value);
    await assert.rejects(
      apply(admin, vacant, vacantBefore.version, { title: "Stale title" }),
      /PT409/,
    );
    const hourly = await rpc(admin, "create_job", [
      json({
        ...draft,
        rate_unit: "per_hour",
        total_amount: 200,
        sessions: [interval(11), interval(12)],
      }),
    ]);
    const hourlyBefore = await snapshot(admin, hourly);
    await apply(admin, hourly, hourlyBefore.version, { amount: 105 });
    const hourlyAfter = await snapshot(admin, hourly);
    assert.deepEqual(
      [hourlyAfter.fields.amount, hourlyAfter.fields.total_amount],
      [105, 200],
    );
    console.log(
      "PASS Draft content, prospective compensation, contract, topics and publication update atomically",
    );

    const job = await rpc(admin, "create_job", [
      json({
        ...draft,
        title: "Fictional accepted linked teaching block",
        status: "published",
        sessions: [interval(15), interval(16)],
      }),
    ]);
    const claim = await accept(job);
    const before = await snapshot(manager, job);
    assert.equal(before.assignment_id, claim);
    const original = await sql(
      `select to_jsonb(c) from public.job_claims c where id=${q(claim)}`,
    );
    const retained =
      await sql(`select id from public.assignment_sessions where claim_id=${q(claim)}
    order by starts_at limit 1`);
    const retainedCourse =
      await sql(`select course_session_id from public.job_sessions where job_id=${q(job)}
    order by starts_at limit 1`);
    const amendmentValues = {
      title: "Fictional revised accepted teaching block",
      description: "Revised accepted description",
      terms: "Current published terms",
      total_amount: 125,
      sessions: [interval(15), interval(17), interval(18)],
    };
    await assert.rejects(
      apply(teacher, job, before.version, amendmentValues),
      /42501/,
    );
    const key = randomUUID();
    const receipt = await apply(
      admin,
      job,
      before.version,
      amendmentValues,
      key,
    );
    assert.equal(receipt.assignment_id, claim);
    assert.ok(receipt.amendment_id);
    assert.deepEqual(
      await apply(admin, job, before.version, amendmentValues, key),
      receipt,
    );
    await assert.rejects(
      apply(
        admin,
        job,
        before.version,
        { ...amendmentValues, amount: 126 },
        key,
      ),
      /22023/,
    );
    assert.equal(
      await sql(
        `select to_jsonb(c) from public.job_claims c where id=${q(claim)}`,
      ),
      original,
    );
    assert.equal(
      await sql(`select amount from public.job_claims where id=${q(claim)}`),
      "100.00",
    );
    assert.equal(
      await sql(`select private.effective_assignment(${q(claim)})->>'amount'`),
      "125",
    );
    const upcoming = (await rpc(teacher, "job_dashboard", [])).next_assignments;
    assert.deepEqual(
      upcoming.find(({ job: entry }) => entry.id === job)?.accepted_fee,
      { total_amount: 125, currency: draft.currency },
    );
    const staffUpcoming = (await rpc(admin, "job_dashboard", []))
      .next_assignments;
    assert.ok(staffUpcoming.every(({ job: entry }) => entry.id !== job));
    assert.equal(
      await sql(`select status||'|'||staff_direct||'|'||(lecturer_approved_at is null)
    from private.assignment_change_requests where claim_id=${q(claim)}`),
      "applied|true|true",
    );
    assert.equal(
      await sql(
        `select count(*) from private.assignment_amendments where claim_id=${q(claim)}`,
      ),
      "1",
    );
    assert.equal(
      await sql(`select amendment.approval_mode||'|'||event.action
    from private.assignment_amendments amendment
    join private.assignment_change_events event on event.change_id=amendment.change_id
    where amendment.id=${q(receipt.amendment_id)}`),
      "staff_correction|apply_staff_direct",
    );
    assert.equal(
      await sql(`select id from public.assignment_sessions where claim_id=${q(claim)}
    and released_at is null order by starts_at limit 1`),
      retained,
    );
    assert.equal(
      await sql(`select course_session_id from public.job_sessions where job_id=${q(job)}
    order by starts_at limit 1`),
      retainedCourse,
    );
    assert.equal(
      await sql(`select count(*) from public.assignment_sessions
    where claim_id=${q(claim)} and released_at is null`),
      "3",
    );
    assert.equal(
      await sql(`select count(*) from private.shared_course_retired_sessions r
    join private.assignment_amendments a on a.change_id=r.group_id where a.id=${q(receipt.amendment_id)}`),
      "1",
    );
    assert.equal(
      (await snapshot(admin, job)).fields.title,
      amendmentValues.title,
    );
    await assert.rejects(
      apply(admin, job, receipt.version, { amount: 125, total_amount: 126 }),
      /22023/,
    );
    console.log(
      "PASS Direct accepted revision preserves the prior agreement and unchanged session IDs without recording lecturer consent",
    );

    const overlap = interval(19);
    await sql(`insert into public.personal_events(user_id,title,starts_at,ends_at)
    values(${q(teacher)},'Fictional calendar commitment',${q(overlap.starts_at)},${q(overlap.ends_at)})`);
    const after = await snapshot(admin, job);
    await assert.rejects(
      apply(admin, job, after.version, { sessions: [overlap] }),
      /23P01/,
    );
    await assert.rejects(
      apply(admin, job, after.version, { status: "archived" }),
      /22023/,
    );
    assert.deepEqual(await snapshot(admin, job), after);
    const linkedId =
      await sql(`select course_session_id from public.job_sessions where job_id=${q(job)}
    order by starts_at desc limit 1`);
    await sql(`insert into private.course_attendance(session_id,user_id,state,register_status)
    values(${q(linkedId)},${q(teacher)},'attended','present')`);
    await assert.rejects(
      apply(admin, job, after.version, {
        sessions: [interval(15), interval(17)],
      }),
      /22023/,
    );
    assert.deepEqual(await snapshot(admin, job), after);
    console.log(
      "PASS Existing calendar commitments, retained attendance and protected status reject the whole edit",
    );

    const commissionInput = { ...draft };
    delete commissionInput.amount;
    delete commissionInput.total_amount;
    delete commissionInput.customer_name;
    const commission = await rpc(admin, "create_commission_job", [
      q(organisation),
      json({
        ...commissionInput,
        title: "Fictional commissioned offer",
        status: "draft",
        gross_amount: 300,
        gross_total_amount: 300,
        sessions: [interval(25)],
      }),
      "null",
      q(randomUUID()),
    ]);
    let commercial = await snapshot(admin, commission);
    await assert.rejects(
      apply(manager, commission, commercial.version, {
        gross_amount: 310,
        gross_total_amount: 310,
      }),
      /42501/,
    );
    const published = await apply(admin, commission, commercial.version, {
      gross_amount: 320,
      status: "published",
    });
    assert.equal(
      (await snapshot(admin, commission)).fields.gross_total_amount,
      320,
    );
    assert.equal(
      (await snapshot(manager, commission)).fields.gross_total_amount,
      null,
    );
    assert.equal((await snapshot(manager, commission)).compensation_cap, null);
    assert.equal(published.assignment_id, null);
    const commissionedClaim = await accept(commission);
    commercial = await snapshot(admin, commission);
    assert.equal(commercial.fields.gross_amount, 320);
    const scoped = await snapshot(manager, commission);
    assert.equal(scoped.can_edit_compensation, true);
    assert.equal(scoped.can_edit_gross, false);
    assert.equal(scoped.fields.gross_amount, null);
    assert.equal(scoped.fields.gross_total_amount, null);
    assert.equal(scoped.fields.amount, commercial.fields.amount);
    assert.deepEqual(scoped.compensation_cap, {
      amount: 320,
      total_amount: 320,
      currency: "AUD",
    });
    await assert.rejects(
      rpc(manager, "save_assignment_change", [
        "null",
        q(commissionedClaim),
        json({
          reason: "Fictional request with a net fee",
          changes: { amount: 171, total_amount: 171 },
        }),
        0,
        q(randomUUID()),
      ]),
      /22023.*Individual agreements are fixed/,
    );
    await assert.rejects(
      apply(manager, commission, scoped.version, { amount: 321 }),
      /22023/,
    );
    const companyPrice = await sql(
      `select to_jsonb(ledger) from private.claim_revenue_ledger ledger where claim_id=${q(commissionedClaim)}`,
    );
    const managementKey = randomUUID();
    const managementChange = {
      amount: 171,
      sessions: [interval(26), interval(27)],
    };
    const adjusted = await apply(
      manager,
      commission,
      scoped.version,
      managementChange,
      managementKey,
    );
    assert.deepEqual(
      await apply(
        manager,
        commission,
        scoped.version,
        managementChange,
        managementKey,
      ),
      adjusted,
    );
    assert.equal(
      await sql(`select state.gross_total_amount||'|'||state.lecturer_net_total_amount||'|'||event.approval_mode
        from private.assignment_financial_amendments state join private.assignment_amendments event on event.id=state.amendment_id
        where state.amendment_id=${q(adjusted.amendment_id)}`),
      "320.00|171.00|staff_correction",
    );
    assert.equal(
      await sql(
        `select to_jsonb(ledger) from private.claim_revenue_ledger ledger where claim_id=${q(commissionedClaim)}`,
      ),
      companyPrice,
    );
    await sql(
      `delete from public.role_permissions where role='management' and permission='finance.manage'`,
    );
    assert.equal((await snapshot(manager, commission)).compensation_cap, null);
    await assert.rejects(
      apply(
        manager,
        commission,
        scoped.version,
        managementChange,
        managementKey,
      ),
      /42501/,
    );
    await sql(
      `insert into public.role_permissions(role,permission) values('management','finance.manage')`,
    );
    commercial = await snapshot(admin, commission);
    await assert.rejects(
      apply(admin, commission, commercial.version, { gross_total_amount: 400 }),
      /22023/,
    );
    const commissionedReceipt = await apply(
      admin,
      commission,
      commercial.version,
      {
        amount: 170,
        sessions: [interval(26), interval(27)],
      },
    );
    assert.equal(commissionedReceipt.assignment_id, commissionedClaim);
    assert.equal(
      await sql(`select gross_total_amount||'|'||lecturer_net_total_amount
    from private.assignment_financial_amendments where amendment_id=${q(commissionedReceipt.amendment_id)}`),
      "320.00|170.00",
    );
    console.log(
      "PASS Commissioned draft gross and accepted net follow their distinct native finance authority",
    );
    let billed = await snapshot(admin, commission);
    const managed = await apply(manager, commission, billed.version, {
      title: "Fictional operational edit by management",
    });
    assert.equal(managed.assignment_id, commissionedClaim);
    billed = await snapshot(admin, commission);
    const [document, version, upload] = Array.from({ length: 3 }, randomUUID);
    await sql(`insert into public.documents(id,owner_id,uploaded_by,scope,kind,original_name,mime_type,size_bytes,status,client_id)
      values(${q(document)},${q(admin)},${q(admin)},'personal','material','Fictional invoice.pdf','application/pdf',100,'clean',${q(upload)});
      insert into public.document_versions(id,document_id,uploaded_by,client_id,version,object_path,original_name,mime_type,size_bytes,status,sha256)
      values(${q(version)},${q(document)},${q(admin)},${q(upload)},1,${q(admin + "/" + version)},'Fictional invoice.pdf','application/pdf',100,'clean',repeat('c',64));
      update public.documents set current_version_id=${q(version)} where id=${q(document)}`);
    const invoice = await rpc(admin, "register_customer_invoice", [
      json({
        claim_ids: [commissionedClaim],
        number: "FICTIONAL-STAFF-EDIT-001",
        issued_on: "2025-01-01",
        due_on: "2025-02-01",
        currency: "AUD",
        total_amount: "320.00",
        difference_reason: "",
        document_version_id: version,
      }),
      q(randomUUID()),
    ]);
    await assert.rejects(
      apply(admin, commission, billed.version, { title: "After billing" }),
      /22023/,
    );
    assert.deepEqual(await snapshot(admin, commission), billed);
    const scopedBilled = await snapshot(manager, commission);
    assert.equal(scopedBilled.compensation_cap, null);
    assert.equal(scopedBilled.can_edit_compensation, false);
    await assert.rejects(
      apply(manager, commission, scopedBilled.version, { amount: 125 }),
      /42501/,
    );
    assert.equal(
      await sql(`select count(*) from private.accounting_customer_items
      where invoice_id=${q(invoice.id)} and claim_id=${q(commissionedClaim)}`),
      "1",
    );

    // A real claim cannot be created after start; seed a retained elapsed
    // assignment to exercise that guard independently of invoice/attendance.
    const [elapsedJob, elapsedClaim, earlierStart, earlierEnd] = [
      randomUUID(),
      randomUUID(),
      "2020-03-01T10:00:00Z",
      "2020-03-01T11:00:00Z",
    ];
    await sql(`insert into public.jobs(id,title,customer_name,delivery_type,status,amount,total_amount,currency,rate_unit,terms,created_by)
      values(${q(elapsedJob)},'Fictional delivered assignment','Fictional company','onsite','filled',100,100,'AUD','fixed_total','Original terms',${q(admin)});
      insert into public.job_sessions(job_id,starts_at,ends_at) values(${q(elapsedJob)},${q(earlierStart)},${q(earlierEnd)});
      insert into public.job_claims(id,job_id,lecturer_id,idempotency_key,amount,total_amount,currency,rate_unit,terms,terms_version)
        values(${q(elapsedClaim)},${q(elapsedJob)},${q(teacher)},${q(randomUUID())},100,100,'AUD','fixed_total','Original terms',1);
      insert into public.assignment_sessions(claim_id,lecturer_id,starts_at,ends_at)
        values(${q(elapsedClaim)},${q(teacher)},${q(earlierStart)},${q(earlierEnd)})`);
    const elapsed = await snapshot(admin, elapsedJob);
    await assert.rejects(
      apply(admin, elapsedJob, elapsed.version, { sessions: [interval(30)] }),
      /22023/,
    );
    assert.deepEqual(await snapshot(admin, elapsedJob), elapsed);
    assert.equal(
      await sql(
        `select count(*) from private.assignment_amendments where claim_id=${q(elapsedClaim)}`,
      ),
      "0",
    );
    console.log(
      "PASS Invoiced and elapsed history reject a direct edit and preserve the original business evidence",
    );
  },
);
