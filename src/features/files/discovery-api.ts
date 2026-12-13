import {
  assertDocumentProgress,
  InvalidDocumentCursor,
} from "./document-cursor";
import { mergeCursorItems } from "../../lib/cursor-rows";
import { isDatabasePermissionDenied } from "../../lib/database-errors";
import { infiniteQueryOptions } from "@tanstack/react-query";
import { z } from "zod";
import { throwPagedReadError } from "../../lib/paged-read";
import { db } from "../../lib/supabase";
import { requireOnline } from "../../lib/online";
import type { Session } from "@supabase/supabase-js";
import { checkedMutationSession } from "../auth/mutation-session";
import type { PortalDocument } from "./api";

import {
  documentCursorSchema,
  documentDiscoveryPageSchema,
  documentOrganisationInputSchema,
  documentOrganisationSchema,
  type DocumentPage,
} from "./schema";

export interface DocumentFilters {
  search: string;
  tag: string;
  folder: string | null;
  owner?: string;
  kind?: string;
  job?: string;
}

type Cursor = z.infer<typeof documentCursorSchema>;

function pageRequest(filters: DocumentFilters, cursor: Cursor | null) {
  return {
    p_search: filters.search,
    p_tag: filters.tag,
    p_folder: filters.folder,
    p_owner: filters.owner ?? null,
    p_kind: filters.kind ?? "",
    p_job: filters.job ?? null,
    p_before_at: cursor?.at ?? null,
    p_before_id: cursor?.id ?? null,
    p_limit: 40,
  };
}

export const documentDiscoveryQuery = (
  actor: string,
  filters: DocumentFilters,
) =>
  infiniteQueryOptions({
    queryKey: ["documents", actor, "discovery", filters],
    initialPageParam: null as Cursor | null,
    queryFn: async ({ pageParam, signal }) => {
      requireOnline();
      const { data, error, status } = await db()
        .rpc("document_discovery", pageRequest(filters, pageParam))
        .abortSignal(signal);
      if (error) throwPagedReadError(error, status);
      const page = documentDiscoveryPageSchema.parse(data);
      if (page.next_cursor) assertDocumentProgress(pageParam, page.next_cursor);
      return page;
    },
    getNextPageParam: (page) =>
      page.has_more ? (page.next_cursor ?? undefined) : undefined,
    staleTime: 15000,
    retry: (attempt, error) =>
      !isDatabasePermissionDenied(error) &&
      !(error instanceof InvalidDocumentCursor) &&
      !(error instanceof z.ZodError) &&
      attempt < 1,
    // Discovery is refreshed on focus/reconnect, explicit refresh or mutations.
    // Do not refetch every loaded history page on a scan/status polling timer.
    refetchInterval: false,
  });

export function discoveredDocuments(
  pages: DocumentPage[] | undefined,
): PortalDocument[] {
  return mergeCursorItems(pages);
}

/** Load the active results for select-all without populating the visible paginated list. */
export async function readAllDocuments(
  filters: DocumentFilters,
  initial: Session,
  signal: AbortSignal,
) {
  const rows = new Map<string, PortalDocument>();
  let cursor: Cursor | null = null;
  for (;;) {
    signal.throwIfAborted();
    const { client, session } = await checkedMutationSession(
      initial.user.id,
      initial,
    );
    const { data, error, status } = await client
      .rpc("document_discovery", pageRequest(filters, cursor))
      .setHeader("Authorization", `Bearer ${session.access_token}`)
      .abortSignal(signal);
    if (error) throwPagedReadError(error, status);
    const page = documentDiscoveryPageSchema.parse(data);
    for (const file of page.items)
      if (!rows.has(file.id)) rows.set(file.id, file);
    if (!page.next_cursor) break;
    assertDocumentProgress(cursor, page.next_cursor);
    cursor = page.next_cursor;
  }
  await checkedMutationSession(initial.user.id, initial);
  signal.throwIfAborted();
  return Array.from(rows.values());
}

export async function saveDocumentOrganisation(
  file: PortalDocument,
  tags: string[],
  folder: string,
  scoped?: { session: Session; signal: AbortSignal },
) {
  requireOnline();
  const input = documentOrganisationInputSchema.parse({ tags, folder });
  const verified =
    scoped &&
    (await checkedMutationSession(scoped.session.user.id, scoped.session));
  const operation = (verified ? verified.client : db()).rpc(
    "save_document_organisation",
    {
      p_document_id: file.id,
      p_payload: input,
      p_expected_version: file.personal_version ?? 0,
    },
  );
  const { data, error } = await (verified && scoped
    ? operation
        .setHeader("Authorization", `Bearer ${verified.session.access_token}`)
        .abortSignal(scoped.signal)
    : operation);
  if (error) throw error;
  return documentOrganisationSchema.parse(data);
}
