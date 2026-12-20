import { queryOptions } from "@tanstack/react-query";
import { db } from "../../lib/supabase";
import { requireOnline } from "../../lib/online";
import { assertDocumentProgress } from "../files/document-cursor";
import {
  qualificationCertificatePage,
  qualificationHistoryPage,
  qualificationReviewSchema,
  type Cursor,
} from "./schema";

export type { Certificate, Cursor } from "./schema";

export const qualificationKey = (actor: string, user: string, topic: string) =>
  ["qualification", actor, user, topic] as const;

// Both qualification endpoints use descending (created_at, id) keysets.
// Certificate IDs identify a version, not its parent document.
function checkPage<T extends { created_at: string }>(
  page: { items: T[]; next_cursor: Cursor | null },
  previous: Cursor | null,
  key: (row: T) => string,
) {
  if (page.items.length > 20) throw new Error("invalid_qualification_page");
  let last = previous;
  for (const item of page.items) {
    const current = { at: item.created_at, id: key(item) };
    assertDocumentProgress(last, current);
    last = current;
  }
  if (
    page.next_cursor &&
    (!page.items.length ||
      last?.id !== page.next_cursor.id ||
      last.at !== page.next_cursor.at)
  )
    throw new Error("invalid_qualification_page");
}

export function qualificationReviewQuery(
  actor: string,
  user: string,
  topic: string,
) {
  return queryOptions({
    queryKey: [...qualificationKey(actor, user, topic), "review"],
    queryFn: async ({ signal }) => {
      const { data, error } = await db()
        .rpc("qualification_review", {
          p_user_id: user,
          p_topic_id: topic,
        })
        .abortSignal(signal);
      if (error) throw error;
      const review = qualificationReviewSchema.parse(data);
      if (review.user_id !== user || review.topic_id !== topic)
        throw new Error("invalid_qualification_target");
      return review;
    },
    retry: false,
    refetchOnWindowFocus: false,
  });
}

export function certificatesQuery(
  actor: string,
  search: string,
  cursor: Cursor | null,
) {
  return queryOptions({
    queryKey: ["qualification-certificates", actor, search, cursor],
    queryFn: async ({ signal }) => {
      const { data, error } = await db()
        .rpc("own_qualification_certificates", {
          p_search: search,
          p_before_at: cursor?.at ?? null,
          p_before_id: cursor?.id ?? null,
          p_limit: 20,
        })
        .abortSignal(signal);
      if (error) throw error;
      const page = qualificationCertificatePage.parse(data);
      checkPage(page, cursor, (row) => row.version_id);
      return page;
    },
    retry: false,
    refetchOnWindowFocus: false,
  });
}

export function qualificationHistoryQuery(
  actor: string,
  user: string,
  topic: string,
  cursor: Cursor | null,
) {
  return queryOptions({
    queryKey: [...qualificationKey(actor, user, topic), "history", cursor],
    queryFn: async ({ signal }) => {
      const { data, error } = await db()
        .rpc("qualification_history", {
          p_user_id: user,
          p_topic_id: topic,
          p_before_at: cursor?.at ?? null,
          p_before_id: cursor?.id ?? null,
          p_limit: 20,
        })
        .abortSignal(signal);
      if (error) throw error;
      const page = qualificationHistoryPage.parse(data);
      checkPage(page, cursor, (row) => row.id);
      return page;
    },
    retry: false,
    refetchOnWindowFocus: false,
  });
}

export async function saveEvidence(
  topic: string,
  version: string | null,
  expected: number,
  request: string,
) {
  requireOnline();
  const { data, error } = await db().rpc("save_qualification_evidence", {
    p_topic_id: topic,
    p_version_id: version,
    p_expected_version: expected,
    p_request_id: request,
  });
  if (error) throw error;
  return qualificationReviewSchema.parse(data);
}

export async function attestEvidence(
  user: string,
  topic: string,
  evidenceId: string,
  until: string | null,
  expected: number,
  request: string,
) {
  requireOnline();
  const { data, error } = await db().rpc("attest_qualification", {
    p_user_id: user,
    p_topic_id: topic,
    p_verified: true,
    p_valid_until: until,
    p_evidence_id: evidenceId,
    p_expected_version: expected,
    p_request_id: request,
  });
  if (error) throw error;
  return qualificationReviewSchema.parse(data);
}

export function qualificationDenied(error: unknown) {
  return (
    (error as { code?: string })?.code === "42501" ||
    (error instanceof Error && error.message === "access_denied")
  );
}
