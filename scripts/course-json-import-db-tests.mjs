/** Exercise exact retries, safe projections and transactional course file binding. */
import assert from "node:assert/strict";
import { createHash, randomUUID } from "node:crypto";
import { quoteSql as q, withTestDatabase } from "./testing/database.mjs";

await withTestDatabase("course_json_import", async ({ sql, actor }) => {
  const [admin, lecturer, setupAdmin, company, destination, topic, doc, version, jobDoc, jobVersion] =
    Array.from({ length: 10 }, () => randomUUID());
  const hash = "a".repeat(64);
  const jobRequest = randomUUID();
  const stagedKeyHex = createHash("sha256")
    .update(["course-json-material-v1", jobRequest, "job_before", "Outline.pdf", "application/pdf", hash].join("\0"))
    .digest("hex");
  const stagedKey = `${stagedKeyHex.slice(0, 8)}-${stagedKeyHex.slice(8, 12)}-8${stagedKeyHex.slice(13, 16)}-${((parseInt(stagedKeyHex[16], 16) & 3) | 8).toString(16)}${stagedKeyHex.slice(17, 20)}-${stagedKeyHex.slice(20, 32)}`;
  await sql(`
    insert into auth.users(id) values (${q(admin)}),(${q(lecturer)}),(${q(setupAdmin)});
    insert into public.user_roles(user_id,role) values (${q(admin)},'management'),(${q(lecturer)},'lecturer'),(${q(setupAdmin)},'admin');
    insert into public.organisations(id,name) values (${q(company)},'Fictional source'),(${q(destination)},'Fictional destination');
    insert into public.topics(id,kind,label_de,label_en) values (${q(topic)},'topic','Fiktives tragbares Modul','Fictional portable module');
    insert into public.documents(id,owner_id,uploaded_by,scope,kind,original_name,mime_type,size_bytes,status,client_id)
      values (${q(doc)},${q(admin)},${q(admin)},'personal','material','Material.pdf','application/pdf',10,'clean',${q(randomUUID())}),
        (${q(jobDoc)},${q(admin)},${q(admin)},'personal','material','Outline.pdf','application/pdf',10,'clean',${q(stagedKey)});
    insert into public.document_versions(id,document_id,uploaded_by,client_id,version,object_path,original_name,mime_type,size_bytes,status,sha256)
      values (${q(version)},${q(doc)},${q(admin)},${q(randomUUID())},1,'fixture/${version}','Material.pdf','application/pdf',10,'clean',${q(hash)}),
        (${q(jobVersion)},${q(jobDoc)},${q(admin)},${q(stagedKey)},1,'fixture/${jobVersion}','Outline.pdf','application/pdf',10,'clean',${q(hash)});
    update public.documents set current_version_id = ${q(version)} where id = ${q(doc)};
    update public.documents set current_version_id = ${q(jobVersion)} where id = ${q(jobDoc)};
  `);
  await actor(setupAdmin, `select public.set_company_premium(${q(company)},true,0,${q(randomUUID())})`);
  const rpc = (who, name, args, method = "POST") => actor(who, `
    set local request.path = ${q(`/rpc/${name}`)};
    set local request.method = ${q(method)};
    select public.require_portal_access();
    select public.${name}(${args})
  `).then(JSON.parse);
  const save = async (id, payload, organisation = company, publish = false, who = admin) =>
    rpc(who, "import_course_json", `${q(id)},${organisation ? q(organisation) : "null"},${q(JSON.stringify(payload))}::jsonb,${publish}`);
  const exportRun = async (id, who = admin, budget = true, materials = true) =>
    rpc(who, "course_json_export", `null,${q(id)},null,${budget},${materials},false`);
  const session = { starts_at: "2042-06-07T08:30:00+02:00", ends_at: "2042-06-07T12:15:00+02:00" };
  const template = {
    format: "luminovia.course",
    version: 1,
    organisation_name: "Fictional destination",
    course: {
      title: "Portable SQL fixture",
      description: "Custom description",
      syllabus: "Two modules",
      prerequisites: "No prerequisite",
      exam_required: true,
      topics: [{ kind: "topic", label_de: "Fiktives tragbares Modul", label_en: "Fictional portable module" }],
      planning_budget: { amount: 425.5, currency: "EUR", rate_unit: "per_day" },
    },
  };
  const payload = {
    ...template,
    run: {
      time_zone: "Europe/Berlin", delivery_type: "online", venue: "Private local value",
      teaching_language: "de", exam_required: false, sessions: [session],
      delivery: { defaults: { mode: "online", meeting_platform: "meet" }, overrides_enabled: false },
    },
    materials: [{ version_id: version, sha256: hash, audience: "staff", category: "material" }],
  };
  const request = randomUUID();
  await assert.rejects(() => save(request, payload, company, false, lecturer), /42501/);
  await assert.rejects(() => save(request, { ...payload, materials: [{ ...payload.materials[0], sha256: "b".repeat(64) }] }), /42501/);
  assert.equal(await sql("select count(*) from public.course_templates where title='Portable SQL fixture'"), "0");
  const result = await save(request, payload);
  assert.deepEqual(await save(request, payload), result);
  await assert.rejects(() => save(request, payload, destination), /PT409/);
  assert.equal(result.job_id, null);
  assert.equal(result.published, false);
  assert.equal(await sql(`select published from public.course_runs where id=${q(result.course_run_id)}`), "f");
  assert.equal(await sql(`select owner_organisation_id from public.course_templates where id=${q(result.template_id)}`), company);
  await assert.rejects(() => exportRun(result.course_run_id, lecturer), /42501/);
  const manifest = await rpc(admin, "course_json_export", `p_run_id => ${q(result.course_run_id)}`, "GET");
  assert.equal(manifest.course.title, template.course.title);
  assert.equal(manifest.course.planning_budget, undefined);
  assert.deepEqual(manifest.materials, []);
  const exported = await exportRun(result.course_run_id);
  assert.equal(exported.organisation_name, "Fictional source");
  assert.deepEqual(exported.course, template.course);
  assert.equal(exported.run.venue, undefined);
  assert.equal(exported.run.exam_required, false);
  assert.equal(exported.run.teaching_language, "de");
  assert.equal(exported.run.delivery.defaults.meeting_platform, "meet");
  assert.equal(new Date(exported.run.sessions[0].starts_at).toISOString(), new Date(session.starts_at).toISOString());
  assert.deepEqual(exported.materials.map(({ name, sha256, size_bytes, audience, category }) => ({ name, sha256, size_bytes, audience, category })),
    [{ name: "Material.pdf", sha256: hash, size_bytes: 10, audience: "staff", category: "material" }]);
  const basic = await exportRun(result.course_run_id, admin, false, false);
  assert.equal(basic.course.planning_budget, undefined);
  assert.deepEqual(basic.materials, []);
  assert.equal(basic.offer, null);
  const onlyTemplate = await save(randomUUID(), template, null);
  assert.equal(onlyTemplate.course_run_id, null);
  const templateExport = await rpc(admin, "course_json_export",
    `p_template_id => ${q(onlyTemplate.template_id)}, p_include_budget => true`, "GET");
  assert.equal(templateExport.run, null);
  assert.equal(templateExport.offer, null);
  assert.deepEqual(templateExport.course, template.course);
  const templateCopy = await save(randomUUID(), templateExport, destination);
  assert.notEqual(templateCopy.template_id, onlyTemplate.template_id);
  const templateCopyExport = await rpc(admin, "course_json_export",
    `p_template_id => ${q(templateCopy.template_id)}, p_include_budget => true`, "GET");
  assert.equal(templateCopy.course_run_id, null);
  assert.deepEqual(templateCopyExport.course, templateExport.course);
  const runCopy = await save(randomUUID(), basic, destination);
  const runCopyExport = await exportRun(runCopy.course_run_id, admin, false, false);
  assert.notEqual(runCopy.course_run_id, result.course_run_id);
  assert.deepEqual(runCopyExport.run, basic.run);
  const invalidTopic = { ...template, course: { ...template.course, topics: [{ ...template.course.topics[0], label_en: "Unknown label" }] } };
  await assert.rejects(() => save(randomUUID(), invalidTopic), /22023/);

  const offer = {
    ...template,
    course: { title: template.course.title, description: template.course.description },
    run: { time_zone: "Europe/Berlin", delivery_type: "onsite", venue: "Fictional training centre", sessions: [session] },
    offer: { linked_course: false, title: "Standalone SQL fixture", audience: "marketplace", terms: "Fictional assignment terms", pricing: { basis: "net", amount: 200, total_amount: 200, currency: "EUR", rate_unit: "fixed_total" } },
    materials: [{ version_id: jobVersion, sha256: hash, audience: "job_before", category: "material" }],
  };
  await assert.rejects(() => save(randomUUID(), { ...offer, course: template.course }), /Standalone offers cannot contain course-specific settings/);
  await assert.rejects(() => save(randomUUID(), offer), /42501/);
  const job = await save(jobRequest, offer);
  assert.deepEqual(await save(jobRequest, offer), job);
  assert.equal(job.course_run_id, null);
  assert.equal(job.template_id, null);
  assert.equal(await sql(`select job_id from public.documents where id=${q(jobDoc)} and scope='job_before'`), job.job_id);
  const exportedJob = await rpc(admin, "course_json_export", `null,null,${q(job.job_id)},false,true`);
  assert.equal(exportedJob.offer.linked_course, false);
  assert.equal(exportedJob.run.venue, offer.run.venue);
  assert.deepEqual(exportedJob.materials, [{ id: jobDoc, version_id: jobVersion, name: "Outline.pdf", sha256: hash, size_bytes: 10, audience: "job_before", category: "material" }]);

  // The repeated filename, checksum and audience reuse v1 only for the
  // first upload. The second version's key binds its original position 3,
  // not its duplicate count or its position after row-lock sorting.
  const duplicateRequest = randomUUID();
  const portableName = "U\u0308bersicht.pdf";
  const [duplicateVersion, firstVersion] = [randomUUID(), randomUUID()].sort();
  const duplicateFiles = [
    { document: randomUUID(), version: firstVersion, name: portableName, audience: "job_before" },
    { document: randomUUID(), version: randomUUID(), name: "Wrap-up.pdf", audience: "job_after" },
    { document: randomUUID(), version: duplicateVersion, name: portableName, audience: "job_before", position: 3 },
  ];
  for (const { document, version: fileVersion, name, audience, position } of duplicateFiles) {
    const storedName = name.normalize("NFC").trim();
    const keyFields = [
      position ? "course-json-material-v2" : "course-json-material-v1", duplicateRequest,
      audience, storedName, "application/pdf", hash,
    ];
    if (position) keyFields.push(String(position));
    const bytes = createHash("sha256").update(keyFields.join("\0")).digest().subarray(0, 16);
    bytes[6] = (bytes[6] & 15) | 128;
    bytes[8] = (bytes[8] & 63) | 128;
    const key = bytes.toString("hex");
    await sql(`
      insert into public.documents(id,owner_id,uploaded_by,scope,kind,original_name,mime_type,size_bytes,status,client_id)
        values (${q(document)},${q(admin)},${q(admin)},'personal','material',${q(storedName)},'application/pdf',10,'clean',${q(key)});
      insert into public.document_versions(id,document_id,uploaded_by,client_id,version,object_path,original_name,mime_type,size_bytes,status,sha256)
        values (${q(fileVersion)},${q(document)},${q(admin)},${q(key)},1,'fixture/${fileVersion}',${q(storedName)},'application/pdf',10,'clean',${q(hash)});
      update public.documents set current_version_id=${q(fileVersion)} where id=${q(document)};
    `);
  }
  const materials = duplicateFiles.map(({ version: fileVersion, audience }) => ({
    version_id: fileVersion, sha256: hash, audience, category: "material",
  }));
  await assert.rejects(() => save(duplicateRequest, { ...offer, materials: [materials[0], materials[2], materials[1]] }), /42501/);
  assert.equal(await sql(`select count(*) from public.documents where scope='personal' and id in (${duplicateFiles.map(({ document }) => q(document)).join(",")})`), "3");
  const duplicateOffer = { ...offer, materials };
  const savedDuplicate = await save(duplicateRequest, duplicateOffer);
  assert.deepEqual(await save(duplicateRequest, duplicateOffer), savedDuplicate);
  const exportedDuplicate = await rpc(admin, "course_json_export", `null,null,${q(savedDuplicate.job_id)},false,true`);
  assert.deepEqual(exportedDuplicate.materials.map(({ version_id }) => version_id).sort(), materials.map(({ version_id }) => version_id).sort());
  assert.equal(exportedDuplicate.materials.filter(({ name, audience }) => name === portableName.normalize("NFC") && audience === "job_before").length, 2);
});
