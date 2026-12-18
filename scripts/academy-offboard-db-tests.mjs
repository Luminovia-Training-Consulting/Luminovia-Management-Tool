/** Validate the portable export's native operator and export filter against a disposable migration replay. */
import assert from "node:assert/strict";
import { createHash, randomUUID } from "node:crypto";
import { spawnSync } from "node:child_process";
import { fileURLToPath } from "node:url";
import { quoteSql as q, withTestDatabase } from "./testing/database.mjs";

const binary =
  process.env.PORTAL_ACADEMY_OPERATOR_BIN ??
  (() => {
    const res = spawnSync(
      "cargo",
      [
        "run",
        "--quiet",
        "--locked",
        "--manifest-path",
        fileURLToPath(new URL("../backend/Cargo.toml", import.meta.url)),
        "--features",
        "finance-db",
        "--bin",
        "luminovia-ops",
        "--",
        "--academy-operator-bin",
      ],
      { encoding: "utf8" },
    );
    if (res.error || res.status !== 0) throw new Error("Academy operator unavailable");
    return res.stdout.trim();
  })();

function operator(mode, input) {
  const { error, status, stdout } = spawnSync(binary, [mode], {
    input,
    env: {},
    encoding: "utf8",
    maxBuffer: 16 * 1024 * 1024,
    timeout: 30_000,
    stdio: [input === undefined ? "ignore" : "pipe", "pipe", "ignore"],
  });
  if (error || status === null)
    throw new Error("Academy operator unavailable");
  if (status !== 0) {
    // Invalid metadata can leave partial frames, never a completed export.
    assert.equal(stdout.split("\n").includes("@complete"), false);
    throw new Error("Academy operator rejected snapshot");
  }
  return stdout;
}

const exportSql = operator("--offboard-read");

// containerSql trims psql output. The filter requires a final newline and EOF.
function filter(facts) {
  const output = operator("--offboard-filter", facts + "\n");
  assert.ok(output.endsWith("@complete\n"));
  return output.slice(0, -1);
}

function sections(output) {
  const result = new Map();
  let key;
  for (const line of output.split("\n")) {
    if (line.startsWith("@")) {
      key = line.slice(1);
      assert.equal(result.has(key), false);
      result.set(key, []);
    } else {
      result.get(key).push(JSON.parse(line));
    }
  }
  return result;
}

await withTestDatabase("academy_offboard", async ({ sql }) => {
  const [
    instance,
    organisation,
    template,
    course,
    session,
    admin,
    participant,
    unrelated,
    share,
    cleanFile,
    personalFile,
    quarantineFile,
    cleanVersion,
    personalVersion,
    quarantineVersion,
    evidenceFile,
    evidenceVersion,
    evidenceId,
    cohort,
    submissionDocument, submissionVersion, withdrawnDocument, withdrawnVersion, onsiteCourse,
  ] = Array.from({ length: 24 }, randomUUID);
  const roster = Buffer.from("%PDF-1.4\nFictional roster\x00\xff\n");
  const rosterHash = createHash("sha256").update(roster).digest("hex");
  const edition = "customer-managed";
  const commit = "ab".repeat(20);
  const now = Date.now();
  const date = (days) => new Date(now + days * 86400000).toISOString();
  const terms = {
    installation_id: instance,
    edition,
    release_commit: commit,
    issued_at: date(-30),
    starts_at: date(-25),
    expires_at: date(-7),
    grace_until: date(-1),
    modules: ["lms"],
    limits: {
      seat_count: 20,
      storage_bytes: 20000000,
      api_requests_per_minute: 60,
    },
  };
  const unprovisioned = await sql(exportSql);
  assert.deepEqual(sections(unprovisioned).get("metadata"), []);
  assert.throws(() => filter(unprovisioned), /operator rejected snapshot/);
  await sql(`
    select private.provision_customer_installation(${q(instance)},${q(edition)});
    select private.apply_verified_installation_licence(${q(JSON.stringify(terms))}::jsonb);
    alter table auth.users add encrypted_password text;
    insert into auth.users(id,email,email_confirmed_at,encrypted_password) values
      (${q(admin)},'admin@example.invalid',now(),'fixture-password-hash'),
      (${q(participant)},'learner@example.invalid',now(),'fixture-password-hash'),
      (${q(unrelated)},'unrelated@example.invalid',now(),'fixture-password-hash');
    insert into public.user_roles(user_id,role) values
      (${q(admin)},'admin'),(${q(participant)},'participant'),(${q(unrelated)},'lecturer');
    insert into public.organisations(id,name) values(${q(organisation)},'Fictional academy');
    insert into public.course_templates(id,title,syllabus)
      values(${q(template)},'Practical fixture','Line 1 & Ä\nLine 2');
    insert into public.course_runs(id,template_id,organisation_id,delivery_type,venue)
      values(${q(course)},${q(template)},${q(organisation)},'online','https://meeting.example.invalid/fictional-test'),
        (${q(onsiteCourse)},${q(template)},${q(organisation)},'onsite','Fictional classroom 3');
    insert into public.course_sessions(id,course_run_id,starts_at,ends_at)
      values(${q(session)},${q(course)},now()-interval '24 hours',now()-interval '23 hours');
    insert into private.course_classes(id,organisation_id,name)
      values(${q(cohort)},${q(organisation)},'Fictional group');
    insert into private.course_class_assignments(course_id,organisation_id,class_id,version)
      values(${q(course)},${q(organisation)},${q(cohort)},1);
    insert into public.course_enrolments(course_run_id,user_id,status,enrolled_by)
      values(${q(course)},${q(participant)},'completed',${q(admin)});
    insert into private.course_attendance(session_id,user_id,state,minutes,register_status,staff_note)
      values(${q(session)},${q(participant)},'attended',60,'present','fixture-staff-internal-note');
    insert into private.course_notebooks(run_id,user_id,body)
      values(${q(course)},${q(participant)},'fixture-private-notebook');
    insert into public.documents(id,owner_id,uploaded_by,scope,kind,original_name,mime_type,size_bytes,status,client_id)
      values
        (${q(cleanFile)},${q(admin)},${q(admin)},'personal','material','Shared.pdf','application/pdf',25,'clean',gen_random_uuid()),
        (${q(personalFile)},${q(admin)},${q(admin)},'personal','material','Unshared.pdf','application/pdf',25,'clean',gen_random_uuid()),
        (${q(quarantineFile)},${q(admin)},${q(admin)},'personal','material','Held.pdf','application/pdf',25,'quarantined',gen_random_uuid());
    insert into public.document_versions(
      id,document_id,uploaded_by,client_id,version,object_path,original_name,mime_type,size_bytes,sha256,status
    )
    values
      (${q(cleanVersion)},${q(cleanFile)},${q(admin)},gen_random_uuid(),1,${q(`${admin}/${cleanFile}/${cleanVersion}`)},'Shared.pdf','application/pdf',25,repeat('a',64),'clean'),
      (${q(personalVersion)},${q(personalFile)},${q(admin)},gen_random_uuid(),1,${q(`${admin}/${personalFile}/${personalVersion}`)},'Unshared.pdf','application/pdf',25,repeat('b',64),'clean'),
      (${q(quarantineVersion)},${q(quarantineFile)},${q(admin)},gen_random_uuid(),1,${q(`${admin}/${quarantineFile}/${quarantineVersion}`)},'Held.pdf','application/pdf',25,null,'quarantined');
    insert into private.course_resources(id,run_id,version_id,audience,category,created_by)
      values(${q(share)},${q(course)},${q(cleanVersion)},'participants','material',${q(admin)});
    insert into private.course_resources(run_id,version_id,audience,category,created_by,removed_at)
      values(${q(course)},${q(personalVersion)},'participants','material',${q(admin)},now());
    insert into public.documents(id,owner_id,uploaded_by,scope,kind,original_name,mime_type,size_bytes,status,client_id)
      values(${q(evidenceFile)},${q(admin)},${q(admin)},'personal','material','Direct roster.pdf','application/pdf',${roster.length},'clean',gen_random_uuid());
    insert into public.document_versions(
      id,document_id,uploaded_by,client_id,version,object_path,original_name,mime_type,size_bytes,sha256,status,scanner_version
    ) values (
      ${q(evidenceVersion)},${q(evidenceFile)},${q(admin)},gen_random_uuid(),1,
      ${q(`${admin}/${evidenceFile}/${evidenceVersion}`)},'Direct roster.pdf','application/pdf',${roster.length},
      ${q(rosterHash)},'clean','Luminovia file format validation v1'
    );
    update public.documents set current_version_id=${q(evidenceVersion)} where id=${q(evidenceFile)};
    insert into private.academy_course_material_intake(version_id,run_id,release_commit,expected_sha256,purpose,session_id)
      values(${q(evidenceVersion)},${q(course)},${q(commit)},${q(rosterHash)},'attendance_evidence',${q(session)});
    insert into private.course_attendance_evidence(id,session_id,version_id,attached_by,source)
      values(${q(evidenceId)},${q(session)},${q(evidenceVersion)},${q(admin)},'academy_scan');
    insert into public.documents(id,owner_id,uploaded_by,scope,kind,original_name,mime_type,size_bytes,status,client_id)
    values
      (${q(submissionDocument)},${q(participant)},${q(participant)},'personal','participant_submission','Private-lab.txt','text/plain',12,'clean',${q(randomUUID())}),
      (${q(withdrawnDocument)},${q(participant)},${q(participant)},'personal','participant_submission','Withdrawn-lab.txt','text/plain',12,'clean',${q(randomUUID())});
    insert into public.document_versions(id,document_id,uploaded_by,client_id,version,object_path,original_name,mime_type,size_bytes,status,sha256,scanner_version)
    values
      (${q(submissionVersion)},${q(submissionDocument)},${q(participant)},${q(randomUUID())},1,${q([participant,submissionDocument,submissionVersion].join("/"))},'Private-lab.txt','text/plain',12,'clean',repeat('a',64),'Luminovia file format validation v1'),
      (${q(withdrawnVersion)},${q(withdrawnDocument)},${q(participant)},${q(randomUUID())},1,${q([participant,withdrawnDocument,withdrawnVersion].join("/"))},'Withdrawn-lab.txt','text/plain',12,'clean',repeat('b',64),'Luminovia file format validation v1');
    update public.documents set current_version_id=${q(submissionVersion)} where id=${q(submissionDocument)};
    update public.documents set current_version_id=${q(withdrawnVersion)} where id=${q(withdrawnDocument)};
    insert into private.course_submissions(version_id, run_id, expected_sha256, withdrawn_at)
    values (${q(submissionVersion)},${q(course)},repeat('a',64),null),(${q(withdrawnVersion)},${q(course)},repeat('b',64),now());
  `);

  assert.equal(
    JSON.parse(await sql("select public.installation_capabilities()"))
      .licence_status,
    "expired",
  );
  await assert.rejects(sql(`set role authenticated;\n${exportSql}`), /42501/);
  await assert.rejects(sql(`set role service_role;\n${exportSql}`), /42501/);
  const operation = randomUUID();
  await sql(`insert into private.deletion_operations(id,actor_id,request_id,plan_id,kind,target_id,scope,authority)
    values(${q(operation)},${q(admin)},${q(randomUUID())},${q(randomUUID())},'document',${q(cleanFile)},
      jsonb_build_array(jsonb_build_object('table','public.documents','predicate',format('x.id=%L::uuid',${q(cleanFile)}))),'owner')`);
  const pending = await sql(exportSql);
  assert.equal(sections(pending).get("metadata")[0].pending, true);
  assert.throws(() => filter(pending), /operator rejected snapshot/);
  await sql(`delete from private.deletion_operations where id=${q(operation)}`);

  const facts = await sql(exportSql);
  assert.equal(sections(facts).get("metadata")[0].pending, false);
  const output = filter(facts);
  const records = sections(output);
  const [metadata] = records.get("metadata");
  assert.equal(Object.hasOwn(metadata, "pending"), false);
  assert.equal(metadata.installation_id, instance);
  assert.equal(metadata.edition, edition);
  assert.equal(metadata.release, commit);
  assert.deepEqual(
    records.get("participants").map(({ id, email }) => ({ id, email })),
    [{ id: participant, email: "learner@example.invalid" }],
  );
  assert.equal(records.get("courses").find(({ id }) => id === course).venue, "");
  assert.equal(records.get("courses").find(({ id }) => id === onsiteCourse).venue, "Fictional classroom 3");
  assert.deepEqual(
    records.get("templates").map(({ id, syllabus }) => ({ id, syllabus })),
    [{ id: template, syllabus: "Line 1 & Ä\nLine 2" }],
  );
  assert.equal(records.get("enrolments")[0].status, "completed");
  assert.equal(records.get("attendance")[0].session_id, session);
  assert.equal(records.get("classes")[0].id, cohort);
  assert.equal(records.get("class_assignments")[0].class_id, cohort);
  assert.deepEqual(
    new Set(records.get("files").map(({ id }) => id)),
    new Set([cleanVersion, evidenceVersion, submissionVersion]),
  );
  const [evidence] = records.get("attendance_evidence");
  assert.equal(evidence.id, evidenceId);
  assert.equal(evidence.version_id, evidenceVersion);
  assert.equal(evidence.resource_id, null);
  assert.equal(evidence.source, "academy_scan");
  const directFile = records
    .get("files")
    .find(({ id }) => id === evidenceVersion);
  assert.equal(directFile.sha256, rosterHash);
  assert.equal(directFile.size_bytes, roster.length);
  const fileLinks = records.get("file_links");
  assert.equal(fileLinks.length, 2);
  assert.equal(fileLinks.find(({version_id}) => version_id === cleanVersion).removed_at, null);
  assert.ok(fileLinks.find(({version_id}) => version_id === personalVersion).removed_at);
  assert.deepEqual(records.get("course_submission_links").map(({run_id, owner_id, version_id}) => ({run_id, owner_id, version_id})), [
    {run_id: course, owner_id: participant, version_id: submissionVersion},
  ]);
  assert.deepEqual(records.get("complete"), []);
  for (const excluded of [
    "https://meeting.example.invalid/fictional-test",
    "fixture-password-hash",
    "fixture-private-notebook",
    "fixture-staff-internal-note",
    "Unshared.pdf",
    "Held.pdf",
    "Withdrawn-lab.txt",
    "admin@example.invalid",
    "unrelated@example.invalid",
  ]) {
    assert.equal(output.includes(excluded), false);
  }
  assert.equal(await sql("select count(*) from public.document_versions"), "6");
  console.log(
    "PASS expired Academy retains a database-operator export of scoped records and approved files",
  );
});
