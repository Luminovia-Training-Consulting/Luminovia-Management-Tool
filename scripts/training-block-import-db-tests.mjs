/** Real PostgreSQL acceptance for fictional imports, review and whole-block assignment. */
import assert from "node:assert/strict";
import { randomUUID } from "node:crypto";
import { quoteSql as q, withTestDatabase } from "./testing/database.mjs";
import { takeoverLecturerFixtures } from "./testing/takeover-fixtures.mjs";

const parallelTitle = "Fictional simultaneous module";
const reviewedTitle = "Reviewed fictional module";
const privateNote = "Private fictional negotiation and outline";
const trainingModule = "fictional-topic-for-qualification";
const customerPlan = 495107;
const targetMargin = 192409;
const lecturerBudget = 302698;
const documentName = "Fictional facilitator outline.pdf";
const documentHash = "ab".repeat(32);
const documentBytes = 58;
const documentPath = "Fictional source archive/" + documentName;
const approval = {
  code: "FICTIONAL",
  description: "Released fictional module outline",
  terms: "Fictional complete-module agreement",
  lecturer_fee_cents: 200000,
  delivery_type: "online",
};

/** Builds explicit example dates and offsets, independent of the private import file. */
function exampleSessions(index) {
  const summer = index >= 16;
  const offset = summer ? "+02:00" : "+01:00";
  const firstMonday = summer ? 1 : 7;
  const days = [0, 1, 2, 3, 4, 7, 8, 9];
  if (index % 2 === 0) days.push(10);
  return days.map((day) => {
    const date = `2041-${summer ? "07" : "01"}-${String(firstMonday + day).padStart(2, "0")}`;
    return {
      starts_at: `${date}T${index === 4 ? "13:15" : "08:00"}:00${offset}`,
      ends_at: `${date}T${index === 4 ? "14:00" : day === 4 ? "11:15" : "13:00"}:00${offset}`,
    };
  });
}

/** Mirrors the production-sized input shape while containing only invented data. */
function fictionalPackage() {
  const jobs = Array.from({ length: 32 }, (_, index) => ({
    external_id: `fictional-block-${index}`,
    module_key:
      index < 5 || index >= 29 ? trainingModule : `fictional-module-${index}`,
    title: index < 2 ? parallelTitle : `Fictional module ${index}`,
    department: "it",
    provisional: [3, 12, 19].includes(index),
    document_status: [0, 4].includes(index)
      ? "archive_match_version_unconfirmed"
      : "missing",
    documents: [0, 4].includes(index)
      ? [
          {
            name: documentName,
            path: documentPath,
            sha256: documentHash,
            bytes: documentBytes,
          },
        ]
      : [],
    sessions: exampleSessions(index),
    description: privateNote,
    customer_fee_cents: customerPlan,
    target_margin_cents: targetMargin,
    lecturer_budget_cents: lecturerBudget,
    standard_fee_cents: 200000,
  }));
  const externalRows = jobs.map((job) => ({
    external_id: job.external_id,
    title: job.title,
    role: "external",
    first_date: job.sessions[0].starts_at.slice(0, 10),
    last_date: job.sessions.at(-1).starts_at.slice(0, 10),
    sessions: job.sessions,
  }));
  return {
    schema_version: 2,
    source_key: "fictional-annual-training",
    source_version: "v2:fictional",
    jobs,
    internal_schedule: [
      ...externalRows,
      ...Array.from({ length: 48 }, (_, index) => ({
        ...externalRows[index % externalRows.length],
        external_id: `fictional-internal-${index}`,
        title: `Fictional private planning row ${index}`,
        role: "internal",
      })),
    ],
  };
}

/** The SQL harness owns its database. It cannot deliver mail or use any real account. */
await withTestDatabase("training_block_import", async ({ sql, actor }) => {
  const [
    admin,
    peerAdmin,
    manager,
    first,
    competitor,
    parallel,
    unqualified,
    outsider,
    company,
    otherCompany,
  ] = Array.from({ length: 10 }, () => randomUUID());
  const lecturers = [first, competitor, parallel, unqualified];
  await sql(`
    insert into auth.users(id,email) values
      ${[admin, peerAdmin, manager, ...lecturers, outsider].map((id, i) => `(${q(id)},'training-fixture-${i}@example.invalid')`).join(",")};
    insert into public.user_roles(user_id,role) values
      (${q(admin)},'admin'),(${q(peerAdmin)},'admin'),(${q(manager)},'management'),
      ${lecturers.map((id) => `(${q(id)},'lecturer')`).join(",")}, (${q(outsider)},'participant');
    insert into public.organisations(id,name) values
      (${q(company)},'Fictional teaching organisation'),(${q(otherCompany)},'Unrelated fictional organisation');
  `);
  await takeoverLecturerFixtures(sql, lecturers);

  const unrelated = randomUUID();
  const [document, matchedVersion, mismatchedVersion] = Array.from(
    { length: 3 },
    () => randomUUID(),
  );
  await sql(`
    insert into public.jobs(id,title,customer_name,delivery_type,status,amount,total_amount,currency,rate_unit,terms)
    values (${q(unrelated)},'Unrelated fictional offer','Unrelated fictional organisation','online',
      'draft',5,5,'EUR','fixed_total','Unrelated terms');
    insert into public.job_sessions(job_id,starts_at,ends_at)
    values (${q(unrelated)},'2041-01-07T08:00:00+01:00','2041-01-07T13:00:00+01:00');
    insert into public.documents(id,owner_id,uploaded_by,scope,kind,original_name,mime_type,size_bytes,status,client_id)
    values (${q(document)},${q(admin)},${q(admin)},'personal','material',${q(documentName)},'application/pdf',${documentBytes},'clean',${q(randomUUID())});
    insert into public.document_versions(id,document_id,uploaded_by,client_id,version,object_path,original_name,mime_type,size_bytes,status,sha256)
    values
      (${q(matchedVersion)},${q(document)},${q(admin)},${q(randomUUID())},1,${q("fictional/" + matchedVersion)},${q(documentName)},'application/pdf',${documentBytes},'clean',${q(documentHash)}),
      (${q(mismatchedVersion)},${q(document)},${q(admin)},${q(randomUUID())},2,${q("fictional/" + mismatchedVersion)},${q(documentName)},'application/pdf',${documentBytes},'clean',${q("ba".repeat(32))});
    update public.documents set current_version_id=${q(mismatchedVersion)} where id=${q(document)};
  `);

  const jsonParam = (value) => `${q(JSON.stringify(value))}::jsonb`;
  /** Executes the public RPC at the caller's real SQL permission boundary. */
  const rpc = (who, expression) =>
    actor(
      who,
      `select coalesce(to_jsonb(public.${expression}),'null'::jsonb)`,
    ).then(JSON.parse);
  const preview = (value = input, who = admin, organisation = company) =>
    rpc(
      who,
      `preview_training_block_import(${q(organisation)},${jsonParam(value)})`,
    );
  const importBlocks = (value, token, who = admin, organisation = company) =>
    rpc(
      who,
      `import_training_blocks(${q(organisation)},${jsonParam(value)},${q(token)})`,
    );
  const inspect = (job, who = admin) =>
    rpc(who, `training_block_review(${q(job)})`);
  const edit = (job, version, action, details = {}, who = admin) =>
    rpc(
      who,
      `review_training_block(${q(job)},${version},${q(action)},${jsonParam(details)})`,
    );
  const respond = (who, job, action) =>
    rpc(who, `respond_to_training_block(${q(job)},${q(action)})`);
  const qualify = (job, lecturer, state, who = admin) =>
    rpc(
      who,
      `set_training_module_qualification(${q(job)},${q(lecturer)},${q(state)},'Fictional evidence reviewed')`,
    );
  /** The native claim contract snapshots terms and uses the caller's retry key. */
  const claim = (who, job, key, version) =>
    rpc(who, `claim_job(${q(job)},${q(key)},${version})`);
  const termsVersion = (job) =>
    sql(`select terms_version from public.jobs where id=${q(job)}`);
  const records = (job) =>
    sql(
      `select count(*) from public.job_claims where job_id=${q(job)} and status='confirmed'`,
    );
  /** Compare exact operational and finance row counts through import and review. */
  const sideEffects = () =>
    sql(`
      select json_build_array(
        (select count(*) from public.notifications),
        (select count(*) from private.notification_email_outbox),
        (select count(*) from private.notification_push_outbox),
        (select count(*) from public.invoices),
        (select count(*) from public.invoice_items),
        (select count(*) from private.claim_revenue_ledger),
        (select count(*) from private.accounting_customer_invoices),
        (select count(*) from private.accounting_customer_payments)
      )
    `);

  const input = fictionalPackage();
  const effectsBefore = await sideEffects();
  const review = await preview();
  assert.equal(review.blocks.length, 32);
  assert.equal(review.internal_rows, 80);
  assert.equal(
    review.blocks.reduce((sum, block) => sum + block.session_count, 0),
    272,
  );
  assert.equal(review.blocks.filter((block) => block.provisional).length, 3);
  assert.ok(review.blocks.every((block) => block.decision === "new"));
  for (const reviewer of [peerAdmin, manager]) {
    const permitted = await preview(input, reviewer);
    assert.deepEqual(permitted.blocks, review.blocks);
  }
  assert.equal(await sql("select count(*) from public.jobs"), "1");
  await assert.rejects(preview(input, first), /42501/);
  await assert.rejects(
    importBlocks(input, review.review_token, first),
    /42501/,
  );
  await assert.rejects(
    importBlocks(input, review.review_token, admin, otherCompany),
    /40001/,
  );
  await assert.rejects(
    preview({
      ...input,
      jobs: [input.jobs[0], { ...input.jobs[1], sessions: [] }],
    }),
    /22023/,
  );
  const invalid = structuredClone(input);
  invalid.jobs[31].sessions[0].ends_at = invalid.jobs[31].sessions[0].starts_at;
  await assert.rejects(
    importBlocks(invalid, review.review_token),
    /22023|40001/,
  );
  const incorrectSummerOffset = structuredClone(input);
  incorrectSummerOffset.jobs[16].sessions[0].starts_at =
    "2041-07-01T08:00:00+01:00";
  await assert.rejects(preview(incorrectSummerOffset), /22023/);
  assert.equal(await sql("select count(*) from public.jobs"), "1");

  const imported = await importBlocks(input, review.review_token);
  assert.equal(imported.imported, 32);
  const retried = await preview();
  assert.ok(
    retried.blocks.every(
      (block) => block.decision === "unchanged" && block.job_id,
    ),
  );
  assert.equal((await importBlocks(input, retried.review_token)).imported, 0);
  assert.equal((await importBlocks(input, review.review_token)).imported, 0);
  const jobs = input.jobs.map(
    ({ external_id }) =>
      retried.blocks.find((block) => block.external_id === external_id).job_id,
  );
  assert.equal(new Set(jobs).size, 32);
  assert.equal(
    await sql(
      `select count(*) from public.jobs where status='draft' and id<>${q(unrelated)}`,
    ),
    "32",
  );
  assert.equal(
    await sql(
      `select count(*) from public.job_sessions where job_id<>${q(unrelated)}`,
    ),
    "272",
  );
  assert.equal(
    await sql(
      `select count(*) from public.jobs where title=${q(parallelTitle)}`,
    ),
    "2",
  );
  assert.equal(await sql(`select count(*) from public.job_claims`), "0");
  assert.equal(
    await sql(
      `select count(*) from private.training_block_internal_schedule where organisation_id=${q(company)}`,
    ),
    "80",
  );
  assert.equal(
    await sql(
      `select count(*) from public.audit_events where action='training_block.imported'`,
    ),
    "32",
  );
  assert.equal(
    await sql(
      `select count(*) from public.job_sessions where job_id=${q(unrelated)} and starts_at='2041-01-07T07:00:00Z' and ends_at='2041-01-07T12:00:00Z'`,
    ),
    "1",
  );
  assert.equal(await sideEffects(), effectsBefore);

  /** Exact persisted dates cross both offsets without synthesizing second Fridays. */
  const schedule = (job) =>
    sql(`
    select json_agg(json_build_array(
      to_char(starts_at at time zone 'UTC','YYYY-MM-DD HH24:MI'),
      to_char(starts_at at time zone 'Europe/Berlin','YYYY-MM-DD HH24:MI'),
      to_char(ends_at at time zone 'Europe/Berlin','HH24:MI')
    ) order by starts_at)
    from public.job_sessions where job_id=${q(job)}
  `).then(JSON.parse);
  const winter = await schedule(jobs[0]);
  const summer = await schedule(jobs[16]);
  assert.equal(winter.length, 9);
  assert.equal((await schedule(jobs[1])).length, 8);
  assert.deepEqual(winter[0], [
    "2041-01-07 07:00",
    "2041-01-07 08:00",
    "13:00",
  ]);
  assert.deepEqual(summer[0], [
    "2041-07-01 06:00",
    "2041-07-01 08:00",
    "13:00",
  ]);
  for (const days of [winter, summer]) {
    assert.equal(days.filter((session) => session[2] === "11:15").length, 1);
    assert.equal(days[4][2], "11:15");
    assert.ok(days.slice(5).every((session) => session[2] === "13:00"));
  }
  assert.equal(await inspect(jobs[0], first), null);
  await assert.rejects(
    actor(first, "select source from private.training_block_imports"),
    /42501/,
  );
  await assert.rejects(
    actor(first, "select source from private.training_block_internal_schedule"),
    /42501/,
  );
  await assert.rejects(rpc(first, `job_detail(${q(jobs[0])})`), /42501/);
  assert.equal(
    await actor(
      first,
      `select count(*) from public.jobs where id=${q(jobs[0])}`,
    ),
    "0",
  );
  await assert.rejects(
    sql(
      `set role anon; select public.preview_training_block_import(${q(company)},${jsonParam(input)})`,
    ),
    /42501/,
  );
  console.log(
    "PASS fictional import preview, atomic rejection, exact term counts, private drafts and idempotent retry",
  );

  // A native course workspace exposes only its exact linked job, and only
  // when both the workspace and training job authorize the current reader.
  const sourceCourseRun = await sql(
    `select course_run_id from public.jobs where id=${q(jobs[0])}`,
  );
  const nativeWorkspace = (reader, projection = "browser_compact") =>
    rpc(reader, `course_workspace(${q(sourceCourseRun)},${q(projection)})`);
  assert.equal((await nativeWorkspace(admin)).training_block_job_id, jobs[0]);
  assert.equal(
    (await rpc(admin, `course_workspace(${q(sourceCourseRun)})`))
      .training_block_job_id,
    jobs[0],
  );
  await assert.rejects(nativeWorkspace(first), /42501/);

  const initial = await inspect(jobs[0]);
  assert.ok(Number.isInteger(initial.version));
  assert.equal(initial.lecturer_fee_cents, null);
  assert.equal(initial.customer_fee_cents, customerPlan);
  assert.equal(initial.target_margin_cents, targetMargin);
  assert.equal(initial.lecturer_budget_cents, lecturerBudget);
  assert.equal(initial.documents[0].path, documentPath);
  assert.equal(initial.documents[0].document_version_id, null);
  const nativeVersion = await sql(
    `select lifecycle_version from public.jobs where id=${q(jobs[0])}`,
  );
  await assert.rejects(
    rpc(
      admin,
      `manage_job_offer(${q(jobs[0])},'published',${nativeVersion},${q(randomUUID())},'{}'::jsonb)`,
    ),
    /22023/,
  );
  const offeredDocument = {
    sha256: documentHash,
    document_version_id: matchedVersion,
    release_to_lecturers: false,
  };
  await assert.rejects(
    edit(jobs[0], initial.version, "review", {
      document_links: [offeredDocument],
    }),
    /22023/,
  );
  await assert.rejects(
    edit(jobs[0], initial.version, "review", {
      document_links: [
        { ...offeredDocument, document_version_id: mismatchedVersion },
      ],
    }),
    /22023/,
  );
  await sql(
    `update public.documents set current_version_id=${q(matchedVersion)} where id=${q(document)}`,
  );
  await assert.rejects(edit(jobs[0], initial.version, "publish"), /22023/);
  await assert.rejects(
    edit(jobs[0], initial.version, "review", approval, first),
    /42501/,
  );
  await edit(jobs[0], initial.version, "review", {
    ...approval,
    title: reviewedTitle,
    document_links: [offeredDocument],
  });
  await assert.rejects(
    edit(jobs[0], initial.version, "review", approval),
    /40001/,
  );
  const revisedInput = structuredClone(input);
  revisedInput.jobs[0].title = "Fictional title in an amended intake";
  const differences = await preview(revisedInput);
  assert.equal(
    differences.blocks.find((block) => block.job_id === jobs[0]).decision,
    "changed",
  );
  assert.equal(
    (await importBlocks(revisedInput, differences.review_token)).imported,
    0,
  );
  assert.equal((await inspect(jobs[0])).title, reviewedTitle);
  assert.equal(await sideEffects(), effectsBefore);

  /** Review and publication use separate versions, so review can never release an offer alone. */
  const publish = async (job, details = approval) => {
    const before = await inspect(job);
    await edit(job, before.version, "review", {
      title: before.title,
      ...details,
    });
    assert.equal(
      await sql(`select status from public.jobs where id=${q(job)}`),
      "draft",
    );
    await edit(job, (await inspect(job)).version, "publish");
    assert.equal(
      await sql(`select status from public.jobs where id=${q(job)}`),
      "published",
    );
  };
  await edit(jobs[0], (await inspect(jobs[0])).version, "publish");
  await publish(jobs[1]);
  await publish(jobs[2]);
  await publish(jobs[4]);
  const conditional = await inspect(jobs[3]);
  await edit(jobs[3], conditional.version, "review", {
    title: conditional.title,
    ...approval,
  });
  await assert.rejects(
    edit(jobs[3], (await inspect(jobs[3])).version, "publish"),
    /22023/,
  );
  const notice = "Unter Vorbehalt – Absage bis zu 1 Monat vorher möglich";
  const conditionalTitle = `${notice} · ${conditional.title}`;
  await edit(jobs[3], (await inspect(jobs[3])).version, "review", {
    title: conditionalTitle,
  });
  await assert.rejects(
    edit(jobs[3], (await inspect(jobs[3])).version, "publish"),
    /22023/,
  );
  await publish(jobs[3], {
    ...approval,
    title: conditionalTitle,
    description: `${notice}\n\n${approval.description}`,
  });
  await qualify(jobs[3], first, "qualified");
  const provisionalOffer = await inspect(jobs[3], first);
  assert.equal(provisionalOffer.provisional, true);
  assert.equal(provisionalOffer.eligibility, "interest");
  assert.ok(provisionalOffer.title.includes(notice));
  assert.ok(provisionalOffer.description.includes(notice));
  await respond(first, jobs[3], "interest");
  await assert.rejects(respond(first, jobs[3], "reserve"), /42501/);
  await assert.rejects(
    claim(first, jobs[3], randomUUID(), await termsVersion(jobs[3])),
    /42501/,
  );
  await assert.rejects(
    rpc(
      admin,
      `confirm_training_block_assignment(${q(jobs[3])},${q(first)},${(await inspect(jobs[3])).version},${q(randomUUID())},'Fictional instructor approval')`,
    ),
    /42501/,
  );
  assert.equal(await records(jobs[3]), "0");
  await edit(jobs[3], (await inspect(jobs[3])).version, "withdraw", {
    reason: "Fictional reservation cleared",
  });
  await publish(jobs[3], {
    ...approval,
    title: conditional.title,
    clear_provisional: true,
    reason: "Fictional reservation cleared",
  });
  const offer = await rpc(unqualified, `job_detail(${q(jobs[0])})`);
  assert.equal(offer.title, reviewedTitle);
  assert.equal(Number(offer.total_amount), 2000);
  assert.equal(offer.currency, "EUR");
  assert.equal(offer.rate_unit, "fixed_total");
  assert.doesNotMatch(
    JSON.stringify(offer),
    /Private fictional negotiation|customer_fee_cents|target_margin_cents|lecturer_budget_cents|commercial_internal|internal_schedule|fictional-internal-|495107|192409|302698/,
  );
  await assert.rejects(rpc(outsider, `job_detail(${q(jobs[0])})`), /42501/);
  const lecturerReview = await inspect(jobs[0], unqualified);
  assert.equal(lecturerReview.lecturer_fee_cents, 200000);
  assert.deepEqual(lecturerReview.documents, []);
  assert.doesNotMatch(
    JSON.stringify(lecturerReview),
    /fictional-internal|Fictional source archive|customer_fee_cents/,
  );
  await assert.rejects(
    qualify(jobs[0], unqualified, "qualified", unqualified),
    /42501/,
  );
  await respond(unqualified, jobs[0], "interest");
  await assert.rejects(respond(unqualified, jobs[0], "reserve"), /42501/);
  await assert.rejects(
    claim(unqualified, jobs[0], randomUUID(), await termsVersion(jobs[0])),
    /42501/,
  );
  assert.equal(await records(jobs[0]), "0");
  // An explicitly published native job can produce an in-app notice. The
  // import/review emitted none and this isolated suite has no delivery service.
  assert.deepEqual(
    JSON.parse(await sideEffects()).slice(1),
    JSON.parse(effectsBefore).slice(1),
  );
  console.log(
    "PASS explicit fee and provisional review, stale writes and lecturer privacy",
  );

  /** First delivery requires a management confirmation and proof that its sessions ended. */
  for (const [index, person] of [first, competitor, parallel].entries()) {
    const historical = jobs[29 + index];
    await publish(historical);
    await qualify(historical, person, "qualified");
    await assert.rejects(
      qualify(historical, person, "completed"),
      /22023|42501/,
    );
    await assert.rejects(
      claim(person, historical, randomUUID(), await termsVersion(historical)),
      /42501/,
    );
    await respond(person, historical, "reserve");
    assert.equal(await records(historical), "0");
    const request = randomUUID();
    const version = (await inspect(historical)).version;
    const manual = () =>
      rpc(
        admin,
        `confirm_training_block_assignment(${q(historical)},${q(person)},${version},${q(request)},'Fictional first assignment approved')`,
      );
    const assigned = await manual();
    assert.equal(assigned.status, "confirmed");
    assert.deepEqual(await manual(), assigned);
    assert.equal(await records(historical), "1");
    await assert.rejects(
      qualify(historical, person, "completed"),
      /22023|42501/,
    );
    // Simulate elapsed teaching in this disposable database after a real confirmation.
    await sql(`
      update public.job_sessions set starts_at=starts_at-interval '60 years',ends_at=ends_at-interval '60 years'
        where job_id=${q(historical)};
      update public.assignment_sessions set starts_at=starts_at-interval '60 years',ends_at=ends_at-interval '60 years'
        where claim_id=${q(assigned.claim_id)};
    `);
    await qualify(historical, person, "completed");
  }

  const keyOne = randomUUID();
  const keyTwo = randomUUID();
  const version = await termsVersion(jobs[0]);
  const requests = [
    [first, keyOne],
    [competitor, keyTwo],
  ];
  const results = await Promise.all(
    requests.map(([who, key]) => claim(who, jobs[0], key, version)),
  );
  const winningIndex = results.findIndex(
    (result) => result.status === "confirmed",
  );
  assert.notEqual(winningIndex, -1);
  assert.equal(
    results.filter((result) => result.status === "confirmed").length,
    1,
  );
  assert.equal(await records(jobs[0]), "1");
  const winner = results[winningIndex];
  const [winnerId, winnerKey] = requests[winningIndex];
  assert.deepEqual(await claim(winnerId, jobs[0], winnerKey, version), winner);
  assert.equal(
    (await nativeWorkspace(winnerId, "browser")).training_block_job_id,
    jobs[0],
  );
  assert.equal(
    await sql(
      `select count(*) from public.assignment_sessions where claim_id=${q(winner.claim_id)} and released_at is null`,
    ),
    "9",
  );
  assert.equal(
    await sql(`select total_amount::numeric=2000 and currency='EUR' and rate_unit='fixed_total' and terms_version=${version}
    from public.job_claims where id=${q(winner.claim_id)}`),
    "t",
  );
  await assert.rejects(
    edit(jobs[0], (await inspect(jobs[0])).version, "review", {
      lecturer_fee_cents: 138000,
    }),
    /22023/,
  );
  assert.equal(
    await sql(
      `select total_amount::numeric=2000 from public.job_claims where id=${q(winner.claim_id)}`,
    ),
    "t",
  );
  const otherLecturer = requests[1 - winningIndex][0];
  /** File authorization is checked through the gateway's underlying native tables. */
  const countReadableFileVersion = (who) =>
    actor(
      who,
      `select count(*) from public.document_versions where id=${q(matchedVersion)}`,
    );
  assert.equal(await countReadableFileVersion(winnerId), "0");
  await assert.rejects(
    edit(jobs[0], (await inspect(jobs[0])).version, "review", {
      document_links: [{ ...offeredDocument, release_to_lecturers: true }],
    }),
    /22023/,
  );
  await edit(jobs[0], (await inspect(jobs[0])).version, "review", {
    document_links: [
      {
        ...offeredDocument,
        release_to_lecturers: true,
        confirm_current_version: true,
      },
    ],
  });
  assert.equal(await countReadableFileVersion(winnerId), "1");
  assert.equal(await countReadableFileVersion(otherLecturer), "0");
  assert.deepEqual((await inspect(jobs[0], winnerId)).documents, [
    {
      name: documentName,
      document_id: document,
      document_version_id: matchedVersion,
    },
  ]);
  // The same version is reachable via the first job. That does not reveal
  // a private association on an unassigned offer reusing those bytes.
  const secondDocumentJob = jobs[4];
  const setSecondDocumentRelease = async (released) =>
    edit(
      secondDocumentJob,
      (await inspect(secondDocumentJob)).version,
      "review",
      {
        document_links: [
          {
            ...offeredDocument,
            release_to_lecturers: released,
            confirm_current_version: released,
          },
        ],
      },
    );
  await setSecondDocumentRelease(false);
  assert.deepEqual((await inspect(secondDocumentJob, winnerId)).documents, []);
  await setSecondDocumentRelease(true);
  assert.deepEqual((await inspect(secondDocumentJob, winnerId)).documents, []);
  await setSecondDocumentRelease(false);

  await sql(
    `update public.documents set current_version_id=${q(mismatchedVersion)} where id=${q(document)}`,
  );
  assert.equal(await countReadableFileVersion(winnerId), "0");
  assert.equal(
    await actor(
      otherLecturer,
      `select count(*) from public.job_claims where id=${q(winner.claim_id)}`,
    ),
    "0",
  );
  assert.equal(
    await actor(
      otherLecturer,
      `select count(*) from public.assignment_sessions where claim_id=${q(winner.claim_id)}`,
    ),
    "0",
  );

  const overlapping = [jobs[1], jobs[2]];
  const versions = await Promise.all(overlapping.map(termsVersion));
  const overlapResults = await Promise.all(
    overlapping.map((job, index) =>
      claim(parallel, job, randomUUID(), versions[index]),
    ),
  );
  assert.equal(
    overlapResults.filter((result) => result.status === "confirmed").length,
    1,
  );
  assert.equal(
    overlapResults.filter((result) => result.status === "conflict").length,
    1,
  );
  const acceptedIndex = overlapResults.findIndex(
    (result) => result.status === "confirmed",
  );
  assert.equal(await records(overlapping[acceptedIndex]), "1");
  assert.equal(await records(overlapping[1 - acceptedIndex]), "0");
  assert.equal(
    (await claim(winnerId, jobs[4], randomUUID(), await termsVersion(jobs[4])))
      .status,
    "confirmed",
    "Matching dates do not conflict when every actual session is disjoint",
  );

  // Restore the verified current version so the other assignment again gives
  // access to the bytes. This confirmed assignment still needs its own release.
  await sql(
    `update public.documents set current_version_id=${q(matchedVersion)} where id=${q(document)}`,
  );
  assert.equal(await countReadableFileVersion(winnerId), "1");
  assert.deepEqual((await inspect(secondDocumentJob, winnerId)).documents, []);
  await setSecondDocumentRelease(true);
  assert.deepEqual((await inspect(secondDocumentJob, winnerId)).documents, [
    {
      name: documentName,
      document_id: document,
      document_version_id: matchedVersion,
    },
  ]);
  console.log(
    "PASS reused exact training-document version requires a release and confirmation on the requested offer",
  );

  await qualify(jobs[3], otherLecturer, "revoked");
  await assert.rejects(
    claim(otherLecturer, jobs[3], randomUUID(), await termsVersion(jobs[3])),
    /42501/,
  );
  await edit(jobs[3], (await inspect(jobs[3])).version, "withdraw", {
    reason: "Fictional offer withdrawn after review",
  });
  assert.equal(
    await sql(`select status from public.jobs where id=${q(jobs[3])}`),
    "draft",
  );
  assert.equal(await inspect(jobs[3], unqualified), null);
  assert.deepEqual(
    JSON.parse(await sideEffects()).slice(1),
    JSON.parse(effectsBefore).slice(1),
  );
  const participantLink = randomUUID();
  await sql(`
    update auth.users set email_confirmed_at=clock_timestamp() where id=${q(outsider)};
    insert into private.company_participant_link_requests
      (id,organisation_id,requested_by,request_id,luminovia_user_id,target_user_id,status,expires_at)
      select ${q(participantLink)},${q(company)},${q(admin)},${q(randomUUID())},
        luminovia_user_id,id,'accepted',clock_timestamp()+interval '1 day'
      from public.profiles where id=${q(outsider)};
    insert into private.company_participant_memberships(organisation_id,user_id,status,link_request_id,invited_by,joined_at)
      values (${q(company)},${q(outsider)},'active',${q(participantLink)},${q(admin)},clock_timestamp());
    insert into public.course_enrolments(course_run_id,user_id,status,enrolled_by)
      values (${q(sourceCourseRun)},${q(outsider)},'enrolled',${q(admin)});
  `);
  const learnerWorkspace = await nativeWorkspace(outsider);
  assert.equal(learnerWorkspace.access.learner, true);
  assert.equal(Object.hasOwn(learnerWorkspace, "training_block_job_id"), false);
  assert.equal(await inspect(jobs[0], outsider), null);
  console.log(
    "PASS only workspace management and its confirmed lecturer receive the linked native training job ID",
  );

  // The handover uses the existing confirmed booking and the replacement's
  // current qualification. A rejected request leaves the original intact.
  await qualify(jobs[0], otherLecturer, "qualified");
  await qualify(jobs[0], otherLecturer, "completed");
  await sql(`
    update public.profiles set display_name='Fictional replacement candidate'
      where id in (${q(otherLecturer)},${q(unqualified)})
  `);
  const lifecycle = await rpc(admin, `job_lifecycle(${q(jobs[0])})`);
  assert.ok(lifecycle.replaceable_claim_ids.includes(winner.claim_id));
  const replacementCandidates = await rpc(
    admin,
    `job_replacement_candidates(${q(winner.claim_id)},'Fictional replacement candidate')`,
  );
  const qualifiedCandidate = replacementCandidates.find(
    ({ id }) => id === otherLecturer,
  );
  const unqualifiedCandidate = replacementCandidates.find(
    ({ id }) => id === unqualified,
  );
  assert.equal(qualifiedCandidate?.eligibility, "eligible");
  assert.equal(unqualifiedCandidate?.eligibility, "not_eligible");
  const replacementRequest = randomUUID();
  const replaceLecturer = (
    who,
    candidate,
    key,
    quote = candidate.terms_version,
    jobVersion = lifecycle.version,
  ) =>
    rpc(
      who,
      `replace_job_lecturer(${q(winner.claim_id)},${q(candidate.id)},${quote},${jobVersion},${q(key)},'Fictional reviewed handover')`,
    );
  await assert.rejects(
    replaceLecturer(winnerId, qualifiedCandidate, replacementRequest),
    /42501/,
  );
  assert.equal(
    (await replaceLecturer(admin, unqualifiedCandidate, randomUUID())).status,
    "not_eligible",
  );
  assert.equal(
    (await replaceLecturer(
      admin,
      qualifiedCandidate,
      replacementRequest,
      qualifiedCandidate.terms_version,
      lifecycle.version - 1,
    )).status,
    "terms_changed",
  );
  assert.equal(
    (await replaceLecturer(
      admin,
      qualifiedCandidate,
      replacementRequest,
      qualifiedCandidate.terms_version - 1,
    )).status,
    "terms_changed",
  );
  assert.equal(
    await sql(`select count(*) from private.training_block_assignment_approvals
      where request_id=${q(replacementRequest)}`),
    "0",
  );
  assert.equal(
    await sql(`select status from public.job_claims where id=${q(winner.claim_id)}`),
    "confirmed",
  );
  const replacement = await replaceLecturer(admin, qualifiedCandidate, replacementRequest);
  assert.equal(replacement.status, "confirmed");
  assert.deepEqual(
    await replaceLecturer(admin, qualifiedCandidate, replacementRequest),
    replacement,
  );
  assert.equal(
    await sql(`select status from public.job_claims where id=${q(winner.claim_id)}`),
    "cancelled",
  );
  assert.equal(
    await sql(`select count(*) from public.assignment_sessions
      where claim_id=${q(replacement.claim_id)} and released_at is null`),
    "9",
  );
  assert.equal(
    await sql(`select count(*) from public.audit_events
      where resource_id=${q(jobs[0])} and action='assignment.lecturer_replaced'`),
    "1",
  );
  console.log("PASS training lecturer replacement enforces qualification, atomic rollback, and replay");

  console.log(
    "PASS first delivery review, completed experience, role isolation, immutable fees, competing claims and retries",
  );
});
