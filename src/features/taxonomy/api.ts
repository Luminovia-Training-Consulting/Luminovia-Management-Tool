/**
 * Shared topic/tool/language catalogue with validated aliases and versions. Save/archive
 * preserves IDs; the server enforces hierarchy and current management capabilities.
 */
import { queryOptions } from "@tanstack/react-query";
import {
  taxonomyPayload,
  type TaxonomyFormValues,
  type TaxonomyTopic,
} from "../../../frontend/shared/operations/taxonomy.ts";
export * from "../../../frontend/shared/operations/taxonomy.ts";
import { directoryParents } from "../../lib/session-directory";
import { db } from "../../lib/supabase";
import { requireOnline } from "../../lib/online";

/** Read the taxonomy_catalogue server projection, propagate RPC errors and scope cached data to the actor and requested resource. */
export const taxonomyQuery = (
  actor: string,
  search = "",
  kind = "",
  archived = false,
) =>
  queryOptions({
    queryKey: ["taxonomy", actor, search, kind, archived],
    queryFn: async ({ signal }) => {
      const result = await db()
        .rpc("taxonomy_catalogue", {
          p_search: search,
          p_kind: kind,
          p_include_archived: archived,
        })
        .abortSignal(signal);
      if (result.error) throw result.error;
      return (result.data ?? []) as TaxonomyTopic[];
    },
    // Keep the search input mounted while a filter request is pending, without
    // carrying another actor's or archive-visibility result into a new scope.
    placeholderData: (previous, query) =>
      query?.queryKey[1] === actor && query.queryKey[4] === archived
        ? previous
        : undefined,
    staleTime: 15000,
  });

/** Lightweight historical label used by the hierarchy display and parent field. */
export type TaxonomyParent = Pick<
  TaxonomyTopic,
  "id" | "label_de" | "label_en" | "archived_at"
>;

/** Read every authorized parent choice without the richer catalogue's 500-result cap. */
export const taxonomyParentsQuery = (actor: string) =>
  queryOptions({
    queryKey: ["taxonomy", actor, "parents"],
    queryFn: async ({ signal }) => {
      const pageSize = 500;
      const indexed = await directoryParents(signal);
      if (import.meta.env.PORTAL_STORAGE_ONLY || indexed !== undefined)
        return indexed!;
      const parents: TaxonomyParent[] = [];
      let after: string | undefined;
      do {
        let request = db()
          .from("topics")
          .select("id,label_de,label_en,archived_at")
          .order("id")
          .limit(pageSize);
        if (after) request = request.gt("id", after);
        const { data, error } = await request.abortSignal(signal);
        if (error) throw error;
        const page = (data ?? []) as TaxonomyParent[];
        parents.push(...page);
        after = page.length === pageSize ? page.at(-1)?.id : undefined;
      } while (after);
      return parents;
    },
    staleTime: 15000,
  });

/** Submit a new or versioned existing entry to the permission-checked RPC. */
export async function saveTaxonomyTopic(
  topic: TaxonomyTopic | null,
  values: TaxonomyFormValues,
) {
  requireOnline();
  const result = await db().rpc("save_taxonomy_topic", {
    p_id: topic?.id ?? null,
    p_payload: taxonomyPayload(values),
    p_version: topic?.version ?? 0,
  });
  if (result.error) throw result.error;
  return result.data as string;
}

/** Archive/reactivate against the expected version without redirecting historical references. */
export async function setTaxonomyArchived(
  topic: TaxonomyTopic,
  archived: boolean,
) {
  requireOnline();
  const result = await db().rpc("set_taxonomy_topic_archived", {
    p_id: topic.id,
    p_archived: archived,
    p_version: topic.version,
  });
  if (result.error) throw result.error;
}
