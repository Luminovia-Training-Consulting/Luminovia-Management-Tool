/** Authenticated search contract: scoped caches, abortable reads and opaque cursors. */
import { infiniteQueryOptions } from "@tanstack/react-query";
import { unifiedSearchPageSchema, type SearchCursor } from "./unified-schema";
import { throwPagedReadError } from "../../lib/paged-read";
import { db } from "../../lib/supabase";

/** The encrypted chat scan reports a deterministic program-limit failure. */
function isChatSearchScanLimit(kind: string, error: unknown) {
  return (
    (kind === "" || kind === "chats") &&
    typeof error === "object" &&
    error !== null &&
    "code" in error &&
    error.code === "54000"
  );
}

/** Authority comes from Auth, while actor only separates browser cache entries. */
export const unifiedSearchQuery = (
  actor: string,
  query: string,
  kind: string,
) =>
  infiniteQueryOptions({
    queryKey: ["unified-search", actor, query, kind],
    enabled: query.length >= 2,
    initialPageParam: null as SearchCursor | null,
    queryFn: async ({ pageParam, signal }) => {
      const { data, error, status } = await db()
        .rpc("unified_search", {
          p_query: query,
          p_kind: kind,
          p_after_kind: pageParam?.kind ?? null,
          p_after_title: pageParam?.title ?? null,
          p_after_id: pageParam?.id ?? null,
          p_limit: 40,
        })
        .abortSignal(signal);
      // This known limit needs a narrower search, not another transport attempt.
      if (isChatSearchScanLimit(kind, error))
        return {
          items: [],
          has_more: false,
          next_cursor: null,
          scanLimit: true,
        };
      if (error) throwPagedReadError(error, status);
      const page = unifiedSearchPageSchema.parse(data);
      const items = page.items.filter((item) => item.kind !== "wiki");
      // The server sorts by kind first. Wiki is last in that order, so its
      // arrival means there are no following kinds visible in the portal.
      const reachedWiki = items.length !== page.items.length;
      return {
        has_more: !reachedWiki && page.has_more,
        next_cursor: reachedWiki ? null : page.next_cursor,
        scanLimit: false,
        items: items.map((item) => {
          if (item.kind === "files") {
            return { ...item, url: `/files#document=${item.id}` };
          }
          if (item.kind === "forum" && item.url.startsWith("/forum?")) {
            return {
              ...item,
              url: item.url.replace("/forum?", "/chats/forum?"),
            };
          }
          return item;
        }),
      };
    },
    getNextPageParam: (page) =>
      page.has_more ? (page.next_cursor ?? undefined) : undefined,
    staleTime: 0,
    // Don't retain private hits or replay old cursor pages after leaving a search.
    gcTime: 0,
  });
