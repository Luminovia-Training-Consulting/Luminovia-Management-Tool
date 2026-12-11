import type { Session } from "@supabase/supabase-js";
import { requireOnline } from "../../lib/online";
import { throwPagedReadError } from "../../lib/paged-read";
import { db } from "../../lib/supabase";
import { checkedMutationSession } from "../auth/mutation-session";
import type { CourseResource, CourseWorkspace } from "./api";
import {
  materialMetadataSchema,
  type MaterialMetadata,
} from "./material-metadata-schema";

export const materialPageSize = 24;

export type CourseMaterial = Pick<
  CourseResource,
  "id" | "name" | "version" | "category"
> & {
  audience: string;
  course_id: string;
  course_title: string;
  organisation_name: string | null;
  can_upload: boolean;
  can_edit_metadata: boolean;
  can_read_metadata_history?: boolean;
  can_reuse?: boolean;
  metadata: MaterialMetadata | null;
  metadata_revision: number;
};

export const emptyMaterialMetadata: MaterialMetadata = {
  title: "",
  description: "",
  subject: "",
  licence: "",
  language: "",
  tags: [],
};
export async function saveMaterialMetadata(
  material: CourseMaterial,
  metadata: MaterialMetadata,
  revision = material.metadata_revision,
  expectedSession?: Session,
) {
  requireOnline();
  const checked = expectedSession
    ? await checkedMutationSession(expectedSession.user.id, expectedSession)
    : null;
  const request = (checked?.client ?? db()).rpc(
    "set_course_material_metadata",
    {
      p_resource_id: material.id,
      p_expected_revision: revision,
      p_metadata: metadata,
    },
  );
  const { data, error } = await (checked
    ? request.setHeader(
        "Authorization",
        `Bearer ${checked.session.access_token}`,
      )
    : request);
  if (error) throw error;
  return data;
}

type CourseMaterialFilters = {
  courseId: string;
  search: string;
  category: string;
};
export type CourseMaterialSession = { actor: string; session: Session | null };

export async function readCourseMaterialPage(
  { courseId, search, category }: CourseMaterialFilters,
  offset: number,
  signal: AbortSignal,
  identity?: CourseMaterialSession,
) {
  const checked = identity
    ? await checkedMutationSession(identity.actor, identity.session)
    : undefined;
  signal.throwIfAborted();
  const request = (checked?.client ?? db())
    .rpc("search_course_materials", {
      p_course_id: courseId || null,
      p_search: search,
      p_category: category || null,
      p_offset: offset,
    })
    .abortSignal(signal);
  const { data, error, status } = await (checked
    ? request.setHeader(
        "Authorization",
        `Bearer ${checked.session.access_token}`,
      )
    : request);
  if (error) throwPagedReadError(error, status);
  return data as CourseMaterial[];
}

/** Follow every page for the current search under the initiating actor. */
export async function readAllCourseMaterials(
  filters: CourseMaterialFilters,
  identity: CourseMaterialSession,
  signal: AbortSignal,
) {
  const selected = new Map<string, CourseMaterial>();
  let nextId: string | undefined;
  for (let offset = 0; ; offset += materialPageSize) {
    const page = await readCourseMaterialPage(
      filters,
      offset,
      signal,
      identity,
    );
    if (nextId && page[0]?.id !== nextId)
      throw new Error("course_material_catalogue_changed");
    for (const row of page.slice(0, materialPageSize))
      selected.set(row.id, row);
    if (page.length <= materialPageSize) break;
    nextId = page[materialPageSize].id;
  }
  await checkedMutationSession(identity.actor, identity.session);
  signal.throwIfAborted();
  return [...selected.values()];
}

export async function readCourseShareRights(
  courseId: string,
  identity: CourseMaterialSession,
  signal: AbortSignal,
) {
  const { client, session } = await checkedMutationSession(
    identity.actor,
    identity.session,
  );
  signal.throwIfAborted();
  const { data, error } = await client
    .rpc("course_workspace", {
      p_run_id: courseId,
      p_projection: "browser_compact",
    })
    .setHeader("Authorization", `Bearer ${session.access_token}`)
    .abortSignal(signal);
  if (error) throw error;
  return (data as CourseWorkspace).resources;
}

/** Remove only the reviewed course share under the initiating account. */
export async function removeCourseMaterialShare(
  courseId: string,
  resourceId: string,
  academy: boolean,
  identity: CourseMaterialSession,
) {
  const { client, session } = await checkedMutationSession(
    identity.actor,
    identity.session,
  );
  const request = academy
    ? client.rpc("academy_course_material_action", {
        p_run_id: courseId,
        p_action: "resource_remove",
        p_id: resourceId,
      })
    : client.rpc("course_workspace_action", {
        p_run_id: courseId,
        p_action: "resource_remove",
        p_payload: { id: resourceId },
        p_expected_version: 0,
      });
  const { data, error } = await request.setHeader(
    "Authorization",
    `Bearer ${session.access_token}`,
  );
  if (error || data?.id !== resourceId) throw error ?? new Error("unconfirmed");
}

/** Update reviewed catalogue fields while preserving the original metadata and revision. */
export async function changeCourseMaterialMetadata(
  material: CourseMaterial,
  change: { archived: boolean } | { tag: string },
  identity: CourseMaterialSession,
) {
  if (
    !material.can_edit_metadata ||
    identity.session?.user.id !== identity.actor
  )
    throw new Error("course_material_edit_unavailable");
  const metadata = { ...emptyMaterialMetadata, ...material.metadata };
  if ("archived" in change) {
    metadata.library_archived = change.archived;
  } else if (
    !metadata.tags.some((tag) => tag.toLowerCase() === change.tag.toLowerCase())
  ) {
    metadata.tags = [...metadata.tags, change.tag];
  }
  const revision = await saveMaterialMetadata(
    material,
    materialMetadataSchema.parse(metadata),
    material.metadata_revision,
    identity.session,
  );
  if (
    revision !== material.metadata_revision &&
    revision !== material.metadata_revision + 1
  )
    throw new Error("unconfirmed");
}
