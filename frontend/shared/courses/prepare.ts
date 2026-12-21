import { z } from "zod";
import { courseJsonFailure } from "./course-json-context";
import {
  courseJsonSha256,
  courseJsonPackageSchema,
  courseJsonImportPayloadSchema,
  decodeCourseJsonBytes,
  type CourseJsonMaterial,
  type CourseJsonPackage,
} from "./course-json-package";

/** Preserve the original retry key for the first copy and use the file's position for subsequent copies. */
export async function uploadIdentity(
  requestId: string,
  file: CourseJsonMaterial,
  duplicatePosition?: number,
) {
  const identity = [
    duplicatePosition === undefined
      ? "course-json-material-v1"
      : "course-json-material-v2",
    requestId.toLowerCase(),
    file.audience,
    file.name.normalize("NFC").trim(),
    file.mime_type,
    file.sha256,
  ];
  if (duplicatePosition !== undefined) identity.push(String(duplicatePosition));
  const bytes = new TextEncoder().encode(identity.join("\0"));
  const digest = await courseJsonSha256(bytes);
  const variant = ((parseInt(digest.charAt(16), 16) & 3) | 8).toString(16);
  return `${digest.slice(0, 8)}-${digest.slice(8, 12)}-8${digest.slice(13, 16)}-${variant}${digest.slice(17, 20)}-${digest.slice(20, 32)}`;
}

type Review = {
  packageData: CourseJsonPackage;
  organisationId: string | null;
  requestId: string;
  publish: boolean;
  assign: boolean;
  existingJobId?: string;
  createCopy?: boolean;
  signal?: AbortSignal;
};

/** Validate every file before the first write. Both UIs bind the same request
 * and attachment identifiers to the same reviewed command. */
export async function prepareCourseJsonImport(
  {
    packageData,
    organisationId,
    requestId,
    publish,
    assign,
    existingJobId,
    createCopy,
    signal,
  }: Review,
  prepareCourseJsonMaterial: (
    item: CourseJsonMaterial,
    clientId: string,
  ) => Promise<string>,
) {
  const requestKey = z.uuid().parse(requestId);
  const target = z.uuid().nullable().parse(organisationId);
  const { materials: embedded = [], ...json } =
    courseJsonPackageSchema.parse(packageData);
  if (
    existingJobId !== undefined &&
    (createCopy ||
      !assign ||
      !publish ||
      !json.offer?.internal_customer_price ||
      !z.uuid().safeParse(existingJobId).success)
  )
    throw new Error("course_json_existing_match");
  // Check all declared bytes before preparing any private uploads.
  for (const [index, file] of embedded.entries()) {
    signal?.throwIfAborted();
    if ((await courseJsonSha256(decodeCourseJsonBytes(file))) !== file.sha256)
      courseJsonFailure(new Error("course_json_material_changed"), {
        material: index + 1,
      });
  }
  if (publish && !json.offer) throw new Error("course_json_offer_required");
  if (assign && (!publish || !json.offer?.assignee))
    throw new Error("course_json_assignment_requires_publication");
  if (json.offer && !assign) delete json.offer.assignee;
  const materials: z.input<typeof courseJsonImportPayloadSchema>["materials"] =
    [];
  const staged = new Set<string>();
  for (const [index, item] of embedded.entries()) {
    const firstIdentity = await uploadIdentity(requestKey, item);
    const clientId = staged.has(firstIdentity)
      ? await uploadIdentity(requestKey, item, index + 1)
      : firstIdentity;
    staged.add(firstIdentity);
    materials.push({
      version_id: await prepareCourseJsonMaterial(item, clientId).catch(
        (error) => courseJsonFailure(error, { material: index + 1 }),
      ),
      sha256: item.sha256,
      audience: item.audience,
      category: item.category,
    });
  }
  return {
    p_request_id: requestKey,
    p_organisation_id: target,
    p_payload: courseJsonImportPayloadSchema.parse({
      ...json,
      materials,
      ...(existingJobId
        ? { offer: { ...json.offer, existing_job_id: existingJobId } }
        : {}),
    }),
    p_publish: publish,
  };
}
