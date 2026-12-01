/** Provision fictional files and agreements for database suites testing other allocation gates. */
import { randomUUID } from "node:crypto";
import { quoteSql as q } from "./database.mjs";

async function file(sql, owner, kind, scanner = null) {
  const [document, version, request] = Array.from({ length: 3 }, randomUUID);
  const hash = "a".repeat(64);
  await sql(`
    insert into public.documents(id,owner_id,uploaded_by,scope,kind,original_name,mime_type,size_bytes,status,client_id)
      values (${q(document)},${q(owner)},${q(owner)},'personal',${q(kind)},'Fixture.pdf','application/pdf',1,'clean',${q(request)});
    insert into public.document_versions(id,document_id,uploaded_by,client_id,version,object_path,original_name,mime_type,size_bytes,status,sha256,scanner_version)
      values (${q(version)},${q(document)},${q(owner)},${q(request)},1,${q(owner + "/" + version)},'Fixture.pdf','application/pdf',1,'clean',${q(hash)},${scanner ? q(scanner) : "null"});
    update public.documents set current_version_id=${q(version)} where id=${q(document)};
  `);
  return { document, version, hash };
}

/** Create passed scan records. Suites that exercise contracts supply their own versions. */
export async function takeoverLecturerFixtures(
  sql,
  lecturers,
  { contract = true } = {},
) {
  for (const lecturer of lecturers) await file(sql, lecturer, "cv");
  if (contract && lecturers.length) {
    await sql(`
      insert into public.contracts(user_id,status,effective_from,version)
      values ${lecturers.map((id) => `(${q(id)},'active','2000-01-01Z',1)`).join(",")}
    `);
  }
}

/** File a cleared agreement for the specific fictional organisation. */
export async function takeoverCompanyFixture(sql, owner, company) {
  const { document, version, hash } = await file(
    sql,
    owner,
    "organisation_contract",
    "Luminovia file format validation v1",
  );
  await sql(`
    insert into private.organisation_contract_files(document_id,version_id,organisation_id,expected_sha256,retained_at)
    values (${q(document)},${q(version)},${q(company)},${q(hash)},now())
  `);
}
