/** Review the selected versions, then use the existing permanent-deletion worker for each file. */
import { documentIndex } from "../files/document-index";
import type { QueryClient } from "@tanstack/react-query";
import type { Session } from "@supabase/supabase-js";
import { checkedMutationSession } from "../auth/mutation-session";
import type { PortalDocument } from "../files/api";
import { fetchDeletionPreview, type DeletionPreview } from "./api";
import { executeBulkDeletion } from "./bulk-course-deletion-api";

type SelectedDocument = Pick<
  PortalDocument,
  "id" | "current_version_id" | "original_name"
>;

export type BulkDocumentDeletionReview = {
  document: SelectedDocument;
  plan: DeletionPreview | null;
  error?: unknown;
};

/** Recheck the selection in chunks against the current document RLS policy. */
async function readSelectedDocuments(
  selection: readonly SelectedDocument[],
  session: Session,
  signal: AbortSignal,
) {
  const rows = new Map<string, SelectedDocument>();
  const size = 50;
  for (let offset = 0; offset < selection.length; offset += size) {
    signal.throwIfAborted();
    const checked = await checkedMutationSession(session.user.id, session);
    const ids = selection.slice(offset, offset + size).map(({ id }) => id);
    const indexed = await documentIndex(
      "documents",
      { ids },
      signal,
      checked.session.access_token,
    );
    if (import.meta.env.PORTAL_STORAGE_ONLY || indexed !== undefined) {
      for (const row of indexed!) rows.set(row.id, row);
      continue;
    }
    const { data, error } = await checked.client
      .from("documents")
      .select("id,current_version_id,original_name")
      .in("id", ids)
      .setHeader("Authorization", `Bearer ${checked.session.access_token}`)
      .abortSignal(signal);
    signal.throwIfAborted();
    if (error) throw error;
    for (const row of data ?? []) rows.set(row.id, row);
  }
  return rows;
}

function isReviewedVersion(
  selected: SelectedDocument,
  current: SelectedDocument | undefined,
) {
  return (
    current !== undefined &&
    current.current_version_id === selected.current_version_id &&
    current.original_name === selected.original_name
  );
}

/** Limit concurrent previews while preserving selection order and every individual result.
 * The server plan binds the complete dependency snapshot for later confirmation. */
export async function reviewBulkDocumentDeletions(
  documents: readonly SelectedDocument[],
  session: Session,
  signal: AbortSignal,
): Promise<BulkDocumentDeletionReview[]> {
  if (new Set(documents.map(({ id }) => id)).size !== documents.length)
    throw new Error("invalid_request");
  const before = await readSelectedDocuments(documents, session, signal);
  const reviews = new Array<BulkDocumentDeletionReview>(documents.length);
  let next = 0;
  async function reviewNext() {
    while (next < documents.length) {
      signal.throwIfAborted();
      const index = next++;
      const document = documents[index];
      try {
        if (!isReviewedVersion(document, before.get(document.id)))
          throw new Error("document_changed");
        const plan = await fetchDeletionPreview(
          "document",
          document.id,
          signal,
          session,
        );
        reviews[index] = { document, plan };
      } catch (error) {
        signal.throwIfAborted();
        if (error instanceof Error && error.message === "account_changed")
          throw error;
        reviews[index] = { document, plan: null, error };
      }
    }
  }
  await Promise.all(
    Array.from({ length: Math.min(4, documents.length) }, reviewNext),
  );
  const reviewed = reviews.flatMap(({ document, plan }) =>
    plan ? [document] : [],
  );
  const after = await readSelectedDocuments(reviewed, session, signal);
  return reviews.map((review) =>
    review.plan &&
    !isReviewedVersion(review.document, after.get(review.document.id))
      ? {
          document: review.document,
          plan: null,
          error: new Error("document_changed"),
        }
      : review,
  );
}

/** Reuse the actor's receipts and exact request IDs when an operation needs recovery. */
export function executeBulkDocumentDeletion(
  client: QueryClient,
  session: Session,
  plans: readonly DeletionPreview[],
  signal?: AbortSignal,
) {
  return executeBulkDeletion(
    client,
    session.user.id,
    "document",
    plans,
    signal,
    session,
  );
}
