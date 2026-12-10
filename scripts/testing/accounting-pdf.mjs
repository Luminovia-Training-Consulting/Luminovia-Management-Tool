import { createHash, randomUUID } from "node:crypto";
import { quoteSql as q } from "./database.mjs";

/** Build a structurally valid PDF containing fictional test data only.
 * @param {string} [label]
 * @returns {Buffer}
 */
export function accountingTestPdf(
  label = "Fictional accounting evidence - no real invoice.",
) {
  const text = label.replace(/[()\\]/g, "\\$&");
  const stream = `BT /F1 10 Tf 20 60 Td (${text}) Tj ET`;
  const objects = [
    "<< /Type /Catalog /Pages 2 0 R >>",
    "<< /Type /Pages /Kids [3 0 R] /Count 1 >>",
    "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 400 120] /Resources << /Font << /F1 5 0 R >> >> /Contents 4 0 R >>",
    `<< /Length ${Buffer.byteLength(stream)} >>\nstream\n${stream}\nendstream`,
    "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>",
  ];
  let pdf = "%PDF-1.4\n";
  const offsets = [0];
  for (const [index, object] of objects.entries()) {
    offsets.push(Buffer.byteLength(pdf));
    pdf += `${index + 1} 0 obj\n${object}\nendobj\n`;
  }
  const start = Buffer.byteLength(pdf);
  pdf += `xref\n0 6\n0000000000 65535 f \n${offsets
    .slice(1)
    .map((offset) => String(offset).padStart(10, "0") + " 00000 n \n")
    .join("")}trailer\n<< /Size 6 /Root 1 0 R >>\nstartxref\n${start}\n%%EOF\n`;
  return Buffer.from(pdf);
}

/** Register fictional PDF metadata without touching Storage. */
export async function seedAccountingEvidenceDocument(
  sql,
  owner,
  status = "clean",
  sameHash,
) {
  const document = randomUUID(),
    version = randomUUID(),
    key = randomUUID();
  const sha = sameHash ?? createHash("sha256").update(document).digest("hex");
  await sql(`
    insert into public.documents(id,owner_id,uploaded_by,scope,kind,original_name,mime_type,size_bytes,status,client_id)
      values(${q(document)},${q(owner)},${q(owner)},'personal','material','Fictional evidence.pdf','application/pdf',100,${q(status)},${q(key)});
    insert into public.document_versions(id,document_id,uploaded_by,client_id,version,object_path,original_name,mime_type,size_bytes,sha256,status)
      values(${q(version)},${q(document)},${q(owner)},${q(key)},1,${q(owner + "/" + version)},'Fictional evidence.pdf','application/pdf',100,${q(sha)},${q(status)});
    update public.documents set current_version_id=${q(version)} where id=${q(document)};
  `);
  return { document, version, sha };
}
