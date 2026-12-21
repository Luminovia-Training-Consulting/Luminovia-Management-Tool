/** Assemble a portable package in the browser. The manifest never leaves
 * the gateway boundary with internal document or resource identifiers. */
import { courseJsonFailure } from "./course-json-context.ts";
import {
  courseJsonSha256,
  encodeCourseJsonBytes,
  courseJsonExportResponseSchema,
  maximumTotalMaterialBytes,
} from "./course-json-package.ts";

type Manifest = NonNullable<
  ReturnType<typeof courseJsonExportResponseSchema.parse>["materials"]
>;
type Source =
  | { kind: "document"; id: string; versionId: string }
  | { kind: "resource"; id: string; name: string; sha256: string };

const mime: Record<string, string> = {
  pdf: "application/pdf",
  png: "image/png",
  jpg: "image/jpeg",
  jpeg: "image/jpeg",
  webp: "image/webp",
  txt: "text/plain",
  docx: "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
  xlsx: "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
  pptx: "application/vnd.openxmlformats-officedocument.presentationml.presentation",
};

export async function exportMaterials(
  manifest: Manifest,
  includeMaterials: boolean,
  read: (source: Source) => Promise<Blob>,
  signal?: AbortSignal,
  remainingBytes = maximumTotalMaterialBytes,
) {
  if (!includeMaterials && manifest.length)
    throw new Error("course_json_material_changed");
  const size = manifest.reduce((total, file) => total + file.size_bytes, 0);
  if (size > Math.min(remainingBytes, maximumTotalMaterialBytes)) {
    throw new Error("course_json_material_limit");
  }
  const materials = [];
  // Download one file at a time to bound memory when processing an archive.
  for (const [index, { id, version_id, ...file }] of manifest.entries()) {
    try {
      signal?.throwIfAborted();
      // A pinned version always identifies a document, including the
      // operator's own imported attachment while the LMS is paused.
      const blob = await read(
        version_id
          ? { kind: "document", id, versionId: version_id }
          : { kind: "resource", id, name: file.name, sha256: file.sha256 },
      );
      signal?.throwIfAborted();
      if (blob.size !== file.size_bytes)
        throw new Error("course_json_material_changed");
      const bytes = new Uint8Array(await blob.arrayBuffer());
      if ((await courseJsonSha256(bytes)) !== file.sha256)
        throw new Error("course_json_material_changed");
      signal?.throwIfAborted();
      const supplied = blob.type.split(";", 1)[0]?.trim();
      const type =
        supplied && supplied !== "application/octet-stream"
          ? supplied
          : mime[file.name.split(".").at(-1)?.toLowerCase() ?? ""];
      if (!type) throw new Error("file_type");
      materials.push({
        ...file,
        mime_type: type,
        content_base64: encodeCourseJsonBytes(bytes),
      });
    } catch (error) {
      courseJsonFailure(error, { material: index + 1 });
    }
  }
  return { materials, size };
}
