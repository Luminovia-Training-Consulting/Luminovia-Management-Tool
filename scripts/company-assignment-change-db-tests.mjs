/** Exercise company proposals and the staff decision on an isolated native database. */
import assert from "node:assert/strict";
import { randomUUID } from "node:crypto";
import { quoteSql as q, withTestDatabase } from "./testing/database.mjs";
import { takeoverLecturerFixtures } from "./testing/takeover-fixtures.mjs";

await withTestDatabase(
  "company_assignment_change",
  async ({ sql, actor }) => {
    const [
      admin,
      lecturer,
      client,
      sibling,
      outsider,
      organisation,
      template,
      run,
      job,
    ] = Array.from({ length: 9 }, randomUUID);
    const identities = [
      [admin, "admin"],
      [lecturer, "lecturer"],
      [client, "client"],
      [sibling, "client"],
      [outsider, "client"],
    ];
    const day = 86_400_000;
    const first = Date.now() + 8 * day;
    const slot = (offset) => ({
      starts_at: new Date(first + offset * day).toISOString(),
      ends_at: new Date(first + offset * day + 3_600_000).toISOString(),
    });
    const sessionRows = [slot(0), slot(1)].map((session) => ({
      ...session,
      id: randomUUID(),
    }));
    await sql(`
    insert into auth.users(id,email,email_confirmed_at)
      values ${identities.map(([id, role], index) => `(${q(id)},${q(`course-company-${role}-${index}@example.invalid`)},now())`).join(",")};
    insert into public.user_roles(user_id,role)
      values ${identities.map(([id, role]) => `(${q(id)},${q(role)})`).join(",")};
    insert into public.organisations(id,name) values (${q(organisation)},'Fictional workshop company');
    insert into public.client_organisation_memberships(organisation_id,user_id)
      values (${q(organisation)},${q(client)}),(${q(organisation)},${q(sibling)});
    insert into public.course_templates(id,title) values (${q(template)},'Fictional workshop');
    insert into public.course_runs(id,template_id,organisation_id)
      values (${q(run)},${q(template)},${q(organisation)});
    insert into public.course_sessions(id,course_run_id,starts_at,ends_at)
      values ${sessionRows.map(({ id, starts_at, ends_at }) => `(${q(id)},${q(run)},${q(starts_at)},${q(ends_at)})`).join(",")};
    insert into public.jobs(id,course_run_id,title,customer_name,delivery_type,status,location,
      amount,total_amount,currency,rate_unit,terms,created_by)
      values (${q(job)},${q(run)},'Fictional workshop','Fictional workshop company','onsite','published',
        'Original venue',100,100,'EUR','fixed_total','Private accepted terms',${q(admin)});
    insert into public.job_sessions(job_id,course_session_id,starts_at,ends_at)
    select ${q(job)},id,starts_at,ends_at from public.course_sessions where course_run_id=${q(run)};
  `);
    await takeoverLecturerFixtures(sql, [lecturer]);

    await sql(`
      update private.delivery_preferences set quiet_start = null, quiet_end = null
      where user_id in (${[admin, lecturer, client, outsider].map(q).join(",")})
    `);
    const service = (call) =>
      sql(
        `begin;set local role service_role;select coalesce(to_jsonb(public.${call}),'null'::jsonb);commit;`,
      ).then(JSON.parse);
    const changeMail = (recipient, changeId) =>
      sql(`
      select delivery.id from private.notification_email_outbox delivery
      join public.notifications notice on notice.id = delivery.notification_id
      where notice.user_id = ${q(recipient)} and notice.kind = 'assignment_change'
        and notice.resource_id = ${q(changeId)} and delivery.occurrence_at = notice.created_at
    `);
    const leaseChangeMail = async (recipient, changeId) => {
      const deliveryId = await changeMail(recipient, changeId);
      assert.ok(deliveryId, "A new assignment change queues an email");
      const lease = (await service("lease_notification_emails(20)")).find(
        ({ id }) => id === deliveryId,
      );
      assert.ok(lease, "The assignment change email can be leased");
      return lease;
    };
    const prepareChangeMail = (lease) =>
      service(
        `prepare_notification_email(${q(lease.id)},${q(lease.lease_token)})`,
      );

    /** Use only the authenticated RPC boundary for submission, reads and decisions. */
    async function rpc(who, name, ...values) {
      const args = values.map((value) =>
        value === null
          ? "null"
          : typeof value === "number" || typeof value === "boolean"
            ? String(value)
            : q(typeof value === "object" ? JSON.stringify(value) : value),
      );
      const output = await actor(
        who,
        `select to_jsonb(public.${name}(${args.join(",")}))`,
      );
      return output ? JSON.parse(output) : null;
    }
    await rpc(admin, "set_job_commission", job, 300, 300, null);
    const claimVersion = Number(
      await sql(
        `select private.role_quote_version(terms_version,${q(lecturer)}) from public.jobs where id=${q(job)}`,
      ),
    );
    const assignment = await rpc(
      lecturer,
      "claim_job",
      job,
      randomUUID(),
      claimVersion,
    );
    assert.equal(assignment.status, "confirmed");
    const claim = assignment.claim_id;

    const candidate = async () =>
      (await rpc(client, "changeable_assignments")).find(
        (item) => item.claim_id === claim,
      );
    const change = async (id, who = client) =>
      (await rpc(who, "assignment_changes", id))[0];
    const submit = (payload, key = randomUUID(), who = client) =>
      rpc(who, "submit_company_assignment_change", claim, payload, key);
    const decide = (
      id,
      action,
      version,
      note = "",
      key = randomUUID(),
      who = admin,
    ) =>
      rpc(
        who,
        "decide_company_assignment_change",
        id,
        action,
        version,
        note,
        key,
      );
    const loaded = await candidate();
    assert.equal(loaded.company_change_editable, true);
    assert.deepEqual(loaded.customer_price, {
      amount: 300,
      total_amount: 300,
      currency: "EUR",
      rate_unit: "fixed_total",
    });
    assert.equal(loaded.current.amount, null);
    assert.equal(loaded.current.terms, null);
    assert.equal(loaded.can_direct_fee_correct, false);
    assert.equal(loaded.can_direct_schedule_correct, false);
    assert.equal(loaded.retirement_candidates, undefined);
    const staffCandidate = (await rpc(admin, "changeable_assignments")).find(
      (item) => item.claim_id === claim,
    );
    assert.equal(staffCandidate.company_change_editable, false);
    assert.equal(staffCandidate.can_direct_fee_correct, true);
    assert.equal(staffCandidate.can_direct_schedule_correct, true);
    assert.deepEqual(
      await rpc(client, "changeable_assignments_for_link", job, null),
      [loaded],
    );
    assert.deepEqual(
      await rpc(admin, "changeable_assignments_for_link", null, claim),
      [staffCandidate],
    );
    assert.deepEqual(
      await rpc(client, "changeable_assignments_for_link", job, randomUUID()),
      [],
    );
    assert.deepEqual(
      await rpc(outsider, "changeable_assignments_for_link", job, null),
      [],
    );
    assert.deepEqual(
      await rpc(admin, "changeable_assignments_for_link", null, null),
      [],
    );
    assert.equal(
      (await rpc(outsider, "changeable_assignments")).some(
        (item) => item.claim_id === claim,
      ),
      false,
    );

    const update = {
      reason: "Fictional request for an additional teaching day",
      source_version: loaded.company_source_version,
      changes: {
        location: "Reviewed venue",
        scope: "Reviewed workshop scope",
        sessions: [slot(0), slot(1), slot(2)],
      },
    };
    await assert.rejects(submit(update, randomUUID(), outsider), /42501/);
    await assert.rejects(submit({ ...update, reason: "" }), /22023/);
    await assert.rejects(
      submit({ ...update, source_version: update.source_version + 1 }),
      /PT409/,
    );
    await assert.rejects(
      submit({ ...update, changes: { sessions: [slot(0), slot(0)] } }),
      /22023/,
    );
    const requestId = randomUUID();
    const id = await submit(update, requestId);
    assert.equal(await submit(update, requestId), id);
    await assert.rejects(
      submit({ ...update, reason: "Retry with a different reason" }, requestId),
      /22023/,
    );
    assert.equal(
      await sql(`select location from public.jobs where id=${q(job)}`),
      "Original venue",
    );
    assert.equal(
      await sql(
        `select count(*) from public.job_sessions where job_id=${q(job)}`,
      ),
      "2",
    );
    const submitted = await change(id);
    assert.equal(submitted.review_mode, "management");
    assert.equal(submitted.status, "submitted");
    assert.equal(submitted.proposed.sessions.length, 3);
    assert.equal(submitted.proposed.amount, null);
    assert.equal(submitted.can_review, false);
    assert.equal(submitted.can_withdraw, false);
    const delayedStaffMail = await leaseChangeMail(admin, id);

    // Revalidate recipient authorization even if a stale or invalid notice is queued.
    await sql(`
      insert into public.notifications(user_id,kind,resource_id)
      values (${q(outsider)},'assignment_change',${q(id)})
    `);
    assert.equal(await prepareChangeMail(await leaseChangeMail(outsider, id)), null);
    assert.equal((await change(id, admin)).can_approve, true);
    assert.deepEqual(await rpc(client, "assignment_changes_for_view", false), [
      submitted,
    ]);
    assert.deepEqual(await rpc(admin, "assignment_changes_for_view", true), []);
    assert.deepEqual(await rpc(sibling, "assignment_changes_for_view", false), []);
    await assert.rejects(change(id, sibling), /42501/);
    await assert.rejects(change(id, lecturer), /42501/);
    await assert.rejects(
      decide(id, "approve", 1, "", randomUUID(), client),
      /42501/,
    );
    await assert.rejects(
      rpc(admin, "assignment_change_action", id, "accept", 1, "", randomUUID()),
      /42501/,
    );
    await assert.rejects(
      rpc(
        admin,
        "assignment_change_action",
        id,
        "apply_direct_correction",
        1,
        "Review through the company decision",
        randomUUID(),
      ),
      /42501/,
    );
    await assert.rejects(decide(id, "approve", 2), /PT409/);

    const decision = randomUUID();
    assert.equal(
      await decide(
        id,
        "approve",
        1,
        "Reviewed new venue and schedule",
        decision,
      ),
      id,
    );
    assert.equal(
      await decide(
        id,
        "approve",
        1,
        "Reviewed new venue and schedule",
        decision,
      ),
      id,
    );
    const approved = await change(id);
    assert.equal(approved.status, "applied");
    // A company decision queues a new state for the requester without changing the existing staff occurrence.
    const staffMail = await prepareChangeMail(delayedStaffMail);
    assert.deepEqual(staffMail.assignment_change, { id, state: "submitted" });
    assert.equal(staffMail.course_heading, "Fictional workshop");
    assert.equal(staffMail.recipient, "course-company-admin-0@example.invalid");
    assert.doesNotMatch(
      JSON.stringify(staffMail),
      /Reviewed workshop scope|additional teaching day|Private accepted terms/,
    );

    const companyMail = await prepareChangeMail(await leaseChangeMail(client, id));
    assert.deepEqual(companyMail.assignment_change, {
      id,
      state: "rescheduled",
    });
    assert.equal(companyMail.course_heading, "Fictional workshop");
    assert.equal(
      companyMail.recipient,
      "course-company-client-2@example.invalid",
    );
    assert.deepEqual(await rpc(client, "assignment_changes_for_view", false), []);
    assert.deepEqual(await rpc(client, "assignment_changes_for_view", true), [
      approved,
    ]);
    assert.deepEqual(await rpc(outsider, "assignment_changes_for_view", true), []);
    assert.equal(approved.lecturer_approved, false);
    assert.deepEqual(
      approved.events.map(({ action }) => action),
      ["submitted", "approved"],
    );
    assert.equal(approved.events[1].note, "Reviewed new venue and schedule");
    assert.equal(
      await sql(`select location from public.jobs where id=${q(job)}`),
      "Reviewed venue",
    );
    assert.equal(
      await sql(
        `select count(*) from public.job_sessions where job_id=${q(job)}`,
      ),
      "3",
    );
    assert.equal(
      await sql(
        `select count(*) from public.assignment_sessions where claim_id=${q(claim)} and released_at is null`,
      ),
      "3",
    );
    assert.equal(
      await sql(
        `select count(*) from private.assignment_amendments where claim_id=${q(claim)}`,
      ),
      "1",
    );
    assert.equal(
      await sql(
        `select approval_mode from private.assignment_amendments where claim_id=${q(claim)}`,
      ),
      "staff_correction",
    );

    const stale = await submit({
      reason: "Fictional simultaneous scope proposal",
      changes: { scope: "Another scope based on the previous dates" },
    });
    const fewer = await submit({
      reason: "Fictional removal of one teaching slot",
      changes: { sessions: [slot(0), slot(2)] },
    });
    const parallel = await Promise.allSettled([
      decide(fewer, "approve", 1),
      decide(fewer, "approve", 1),
    ]);
    assert.equal(
      parallel.filter((entry) => entry.status === "fulfilled").length,
      1,
    );
    assert.match(
      String(parallel.find((entry) => entry.status === "rejected")?.reason),
      /PT409/,
    );
    await assert.rejects(decide(stale, "approve", 1), /PT409/);
    assert.equal(
      await sql(
        `select count(*) from public.job_sessions where job_id=${q(job)}`,
      ),
      "2",
    );
    assert.equal(
      await sql(
        `select count(*) from public.assignment_sessions where claim_id=${q(claim)} and released_at is null`,
      ),
      "2",
    );

    // The released correction flow still owns its separate draft and action.
    const staffDraft = await rpc(
      admin,
      "save_assignment_change",
      null,
      claim,
      {
        reason: "Fictional staff correction to an existing teaching slot",
        changes: {
          direct_schedule_correction: true,
          sessions: [slot(0), slot(3)],
        },
      },
      0,
      randomUUID(),
    );
    const { channels, version: channelVersion } = await rpc(
      admin,
      "notification_channel_preferences",
    );
    channels.email.events = false;
    await rpc(
      admin,
      "save_notification_channel_preferences",
      channels,
      channelVersion,
    );
    const staffReview = await change(staffDraft, admin);
    assert.equal(staffReview.review_mode, undefined);
    assert.equal(staffReview.can_apply_direct_correction, true);
    await rpc(
      admin,
      "assignment_change_action",
      staffDraft,
      "apply_direct_correction",
      staffReview.version,
      "Confirmed independent staff correction",
      randomUUID(),
    );
    assert.equal((await change(staffDraft, admin)).applied_as_correction, true);
    assert.equal(await changeMail(admin, staffDraft), "");
    const lecturerMail = await prepareChangeMail(await leaseChangeMail(lecturer, staffDraft));
    assert.deepEqual(lecturerMail.assignment_change, {
      id: staffDraft,
      state: "rescheduled",
    });
    assert.equal(
      lecturerMail.recipient,
      "course-company-lecturer-1@example.invalid",
    );

    // Register the original invoice through its owning command. The company
    // may still request a review after this accounting boundary is reached.
    const [document, version, upload] = Array.from({ length: 3 }, randomUUID);
    await sql(`
      insert into public.documents(id,owner_id,uploaded_by,scope,kind,original_name,mime_type,size_bytes,status,client_id)
        values(${q(document)},${q(admin)},${q(admin)},'personal','material','Fictional invoice.pdf','application/pdf',100,'clean',${q(upload)});
      insert into public.document_versions(id,document_id,uploaded_by,client_id,version,object_path,original_name,mime_type,size_bytes,sha256,status)
        values(${q(version)},${q(document)},${q(admin)},${q(upload)},1,${q(`${admin}/${version}`)},'Fictional invoice.pdf',
          'application/pdf',100,${q("c".repeat(64))},'clean');
      update public.documents set current_version_id=${q(version)} where id=${q(document)};
    `);
    await rpc(
      admin,
      "register_customer_invoice",
      {
        claim_ids: [claim],
        number: "Fictional invoice-1",
        issued_on: new Date().toISOString().slice(0, 10),
        due_on: new Date(Date.now() + 14 * day).toISOString().slice(0, 10),
        currency: "EUR",
        total_amount: "300.00",
        document_version_id: version,
        difference_reason: "",
      },
      randomUUID(),
    );
    assert.equal((await candidate()).company_change_editable, true);
    const price = await submit({
      reason: "Fictional customer budget revision",
      changes: { gross_amount: 330, gross_total_amount: 330 },
    });
    const priceReview = await change(price, admin);
    assert.equal(priceReview.can_review, true);
    assert.equal(priceReview.can_approve, false);
    assert.equal(priceReview.customer_price.proposed.total_amount, 330);
    await assert.rejects(decide(price, "approve", 1), /PT409/);
    await assert.rejects(decide(price, "reject", 1), /22023/);
    await decide(
      price,
      "reject",
      1,
      "The accepted customer agreement still applies.",
    );
    assert.equal((await change(price)).status, "rejected");
    assert.equal(
      await sql(
        `select gross_total_amount from private.claim_revenue_ledger where claim_id=${q(claim)}`,
      ),
      "300.00",
    );
    assert.equal(
      await sql(`select invoice.total_amount from private.accounting_customer_items item
        join private.accounting_customer_invoices invoice on invoice.id=item.invoice_id where item.claim_id=${q(claim)}`),
      "300.00",
    );
    assert.equal(
      await sql(
        `select count(*) from public.audit_events where resource_id=${q(price)} and action like 'assignment.change.company_%'`,
      ),
      "2",
    );

    // Closed history above the page limit must never displace a visible open request.
    await sql(`
      insert into private.assignment_change_requests (
        claim_id,requester_id,lecturer_id,reason,status,original,proposed,source_hash,created_at)
      select claim_id,requester_id,lecturer_id,reason,'rejected',original,proposed,source_hash,
        now() + (entry / 3) * interval '1 second'
      from private.assignment_change_requests, generate_series(1,251) entry
      where id=${q(price)};
    `);
    const openDesk = await rpc(admin, "assignment_changes_for_view", false);
    assert.ok(openDesk.some((item) => item.id === stale));
    assert.ok(openDesk.every((item) => item.status === "submitted"));
    const deskHistory = await rpc(admin, "assignment_changes_for_view", true);
    assert.equal(deskHistory.length, 250);
    assert.ok(deskHistory.every((item) => item.status === "rejected"));

    // The compact desk walks past the compatibility cap with equal timestamps
    // and preserves the current customer and staff scopes independently.
    const pageName = "assignment_change_cases_page";
    const newOpen = await rpc(admin, pageName, false);
    assert.ok(newOpen.items.some((item) => item.id === stale));
    assert.ok(newOpen.items.every((item) => item.status === "submitted"));
    let page = await rpc(admin, pageName, true);
    const seen = new Set();
    assert.equal(page.items.length, 40);
    while (true) {
      for (const item of page.items) {
        assert.ok(!seen.has(item.id));
        seen.add(item.id);
        assert.ok(!("events" in item));
        assert.ok(!("terms" in item.original));
      }
      if (!page.next_cursor) break;
      assert.ok(seen.size <= 300);
      page = await rpc(admin, pageName, true, page.next_cursor.at, page.next_cursor.id);
    }
    assert.ok(seen.size > deskHistory.length);
    const companyHistory = await rpc(client, pageName, null, null, null, job, null, true);
    assert.ok(companyHistory.items.some((item) => item.id === price));
    assert.ok(companyHistory.items.every((item) =>
      item.review_mode === "management" && item.original.job_id === job && item.lecturer_name === null));
    assert.deepEqual(
      (await rpc(outsider, pageName, null, null, null, job, null, true)).items,
      [],
    );
    assert.deepEqual(
      (await rpc(admin, pageName, null, null, null, job, randomUUID())).items,
      [],
    );
    await assert.rejects(rpc(admin, pageName, true, new Date().toISOString()), /22023/);
    await assert.rejects(
      actor(admin, `set local request.method = 'GET'; select public.${pageName}(false)`),
      /PT405/,
    );

    await sql(
      `update public.client_organisation_memberships set removed_at=now() where user_id=${q(client)} and organisation_id=${q(organisation)}`,
    );
    await assert.rejects(change(id), /42501/);
    await assert.rejects(submit(update, requestId), /42501/);
    console.log(
      "PASS scoped company intake, immutable price, add/remove dates, retries, audit, and decisions without lecturer consent",
    );
  },
  { verbose: true },
);
