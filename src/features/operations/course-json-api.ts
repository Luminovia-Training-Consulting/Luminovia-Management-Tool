/** Exchange course JSON through current, session-bound database and private file gateways. */
import { courseJsonFailure } from "./course-json-context";
import { documentIndex } from "../files/document-index";
import type { Session } from "@supabase/supabase-js";
import { z } from "zod";
import { checkedMutationSession } from "../auth/mutation-session";
import { downloadDocument, uploadDocument } from "../files/api";
import { readPortalDocument } from "../learning/api";
import { downloadCourseJson } from "./course-json-download";
import {
  companyCourseJsonImportReceiptSchema,
  companyCourseJsonRejection,
  courseJsonExportResponseSchema,
  courseJsonImportPayloadSchema,
  courseJsonImportReceiptSchema,
  courseJsonPackageSchema,
  courseJsonSha256,
  decodeCourseJsonBytes,
  encodeCourseJsonBytes,
  isCourseJsonJobFile,
  type CourseJsonImportReceipt,
  type CourseJsonMaterial,
  type CourseJsonPackage,
} from "./course-json-package";

type ExportInput = {
  session: Session;
  templateId?: string | null;
  runId?: string | null;
  jobId?: string | null;
  includeBudget: boolean;
  includeMaterials: boolean;
  includeAssignee?: boolean;
  signal?: AbortSignal;
};

export async function exportCourseJsonPackage(input: ExportInput) {
  const { session: initial, templateId, runId, jobId, signal } = input;
  if ([templateId, runId, jobId].filter(Boolean).length !== 1)
    throw new Error("course_json_export_source");
  const actor = initial.user.id;
  const { client, session } = await checkedMutationSession(actor, initial);
  signal?.throwIfAborted();
  const request = client
    .rpc("course_json_export", {
      p_template_id: templateId ?? null,
      p_run_id: runId ?? null,
      p_job_id: jobId ?? null,
      p_include_budget: input.includeBudget,
      p_include_materials: input.includeMaterials,
      p_include_assignee: input.includeAssignee ?? false,
    })
    .setHeader("Authorization", `Bearer ${session.access_token}`);
  const { data, error, status } = await (signal
    ? request.abortSignal(signal)
    : request);
  if (error) courseJsonFailure(error, { status });
  const { materials: manifest = [], ...json } =
    courseJsonExportResponseSchema.parse(data);
  if (
    manifest.reduce((total, file) => total + file.size_bytes, 0) >
    24 * 1024 * 1024
  )
    throw new Error("course_json_material_limit");
  const materials: unknown[] = [];
  for (const { id, version_id, ...file } of manifest) {
    try {
      signal?.throwIfAborted();
      const blob = isCourseJsonJobFile(file.audience)
        ? await downloadDocument(id, version_id, signal, initial)
        : await readPortalDocument(
            { kind: "resource", id },
            signal,
            actor,
            initial,
          );
      if (blob.size !== file.size_bytes)
        throw new Error("course_json_material_changed");
      const bytes = new Uint8Array(await blob.arrayBuffer());
      if ((await courseJsonSha256(bytes)) !== file.sha256)
        throw new Error("course_json_material_changed");
      materials.push({
        ...file,
        mime_type: blob.type.split(";", 1)[0].trim(),
        content_base64: encodeCourseJsonBytes(bytes),
      });
    } catch (error) {
      courseJsonFailure(error, { material: materials.length + 1 });
    }
  }
  await checkedMutationSession(actor, initial);
  signal?.throwIfAborted();
  const portable = courseJsonPackageSchema.parse({ ...json, materials });
  const title = portable.offer?.title ?? portable.course.title;
  const filename = title
    .replace(/[\\/:*?"<>|\p{Cc}]/gu, "-")
    .trim()
    .slice(0, 100);
  downloadCourseJson(portable, `${filename || "luminovia-kurs"}.json`);
}

/** Preserve the original retry key for the first copy and use the file's position for subsequent copies. */
async function uploadIdentity(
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
  const variant = ((parseInt(digest[16], 16) & 3) | 8).toString(16);
  return `${digest.slice(0, 8)}-${digest.slice(8, 12)}-8${digest.slice(13, 16)}-${variant}${digest.slice(17, 20)}-${digest.slice(20, 32)}`;
}

/** A committed job attachment has changed scope. Reuse its exact version on response-loss retries. */
async function prepareCourseJsonMaterial(
  item: CourseJsonMaterial,
  clientId: string,
  initial: Session,
  signal?: AbortSignal,
) {
  const actor = initial.user.id;
  if (isCourseJsonJobFile(item.audience)) {
    const { client, session } = await checkedMutationSession(actor, initial);
    signal?.throwIfAborted();
    const indexed = await documentIndex(
      "retry",
      {
        owner: actor,
        client: clientId,
        scope: item.audience,
      },
      signal,
      session.access_token,
    ).catch((error) => courseJsonFailure(error, { step: "lookup" }));
    if (indexed) return indexed;
    if (!import.meta.env.PORTAL_STORAGE_ONLY && indexed === undefined) {
      const lookup = client
        .from("documents")
        .select("current_version_id")
        .eq("owner_id", actor)
        .eq("client_id", clientId)
        .eq("kind", "material")
        .eq("scope", item.audience)
        .eq("status", "clean")
        .is("deleted_at", null)
        .setHeader("Authorization", `Bearer ${session.access_token}`);
      const { data, error } = await (
        signal ? lookup.abortSignal(signal) : lookup
      ).maybeSingle<{ current_version_id: string | null }>();
      if (error) courseJsonFailure(error, { step: "lookup" });
      if (data?.current_version_id) return data.current_version_id;
    }
  }
  signal?.throwIfAborted();
  const uploaded = await uploadDocument(
    new File([decodeCourseJsonBytes(item)], item.name.normalize("NFC").trim(), {
      type: item.mime_type,
    }),
    {
      scope: "personal",
      kind: "material",
      clientId,
      expectedActor: actor,
      expectedSession: initial,
    },
  ).catch((error) => courseJsonFailure(error, { step: "upload" }));
  if (uploaded.status !== "clean" || !uploaded.current_version_id)
    throw new Error("course_json_material_pending");
  return uploaded.current_version_id;
}

// Only a confirmed authentication rejection can trigger one replay. Keep the
// reviewed arguments, upload versions and request ID, even across token rotation.
async function sendImport(
  initial: Session,
  signal: AbortSignal | undefined,
  send: (
    client: Awaited<ReturnType<typeof checkedMutationSession>>["client"],
    token: string,
  ) => Promise<{ data: unknown; error: unknown; status: number }>,
) {
  const actor = initial.user.id;
  const checked = await checkedMutationSession(actor, initial);
  signal?.throwIfAborted();
  const token = checked.session.access_token;
  let result = await send(checked.client, token);
  if (result.status === 401) {
    signal?.throwIfAborted();
    let current = await checkedMutationSession(actor, initial);
    if (current.session.access_token === token) {
      const refreshed = await current.client.auth.refreshSession();
      if (refreshed.error) throw new Error("account_changed");
      current = await checkedMutationSession(actor, initial);
    }
    signal?.throwIfAborted();
    if (current.session.access_token === token)
      throw new Error("account_changed");
    result = await send(current.client, current.session.access_token);
    if (result.status === 401)
      courseJsonFailure(result.error ?? new Error("account_changed"), {
        status: 401,
      });
  }
  if (result.error) courseJsonFailure(result.error, { status: result.status });
  await checkedMutationSession(actor, initial);
  signal?.throwIfAborted();
  return result.data;
}

type ImportInput = {
  session: Session;
  packageData: CourseJsonPackage;
  organisationId: string | null;
  requestId: string;
  publish: boolean;
  assign: boolean;
  existingJobId?: string;
  createCopy?: boolean;
  signal?: AbortSignal;
};

export async function importCourseJsonPackage({
  session: initial,
  packageData,
  organisationId,
  requestId,
  publish,
  assign,
  existingJobId,
  createCopy,
  signal,
}: ImportInput): Promise<CourseJsonImportReceipt> {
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
  const actor = initial.user.id;
  await checkedMutationSession(actor, initial);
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
      version_id: await prepareCourseJsonMaterial(
        item,
        clientId,
        initial,
        signal,
      ).catch((error) => courseJsonFailure(error, { material: index + 1 })),
      sha256: item.sha256,
      audience: item.audience,
      category: item.category,
    });
  }
  const args = {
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
  const data = await sendImport(initial, signal, async (client, token) => {
    const request = (
      createCopy === undefined
        ? client.rpc("import_course_json", args)
        : client.rpc("import_course_json_batch_item", {
            ...args,
            p_create_copy: createCopy,
          })
    ).setHeader("Authorization", `Bearer ${token}`);
    // The marker selects the compatible command, never the actor or permissions.
    if (
      args.p_publish &&
      args.p_payload.offer?.internal_customer_price &&
      args.p_payload.offer.assignee
    ) {
      request.setHeader("X-Luminovia-Exchange", "internal-eur-v1");
    }
    return signal ? request.abortSignal(signal) : request;
  });
  return courseJsonImportReceiptSchema.parse(data);
}

/** Import an own company draft or send a proposed gross customer budget through the company review queue. */
export async function importCompanyCourseJsonPackage({
  session: initial,
  packageData,
  organisationId,
  requestId,
  createCopy,
  signal,
}: Omit<ImportInput, "publish" | "assign">) {
  const parsed = courseJsonPackageSchema.parse(packageData);
  if (companyCourseJsonRejection(parsed))
    throw new Error("company_course_json_package");
  const args = {
    p_request_id: z.uuid().parse(requestId),
    p_organisation_id: z.uuid().parse(organisationId),
    p_payload: courseJsonImportPayloadSchema.parse({
      ...parsed,
      materials: [],
    }),
  };
  const data = await sendImport(initial, signal, async (client, token) => {
    const request = (
      createCopy === undefined
        ? client.rpc("company_import_course_json", args)
        : client.rpc("company_import_course_json_batch_item", {
            ...args,
            p_create_copy: createCopy,
          })
    ).setHeader("Authorization", `Bearer ${token}`);
    return signal ? request.abortSignal(signal) : request;
  });
  return companyCourseJsonImportReceiptSchema.parse(data);
}
