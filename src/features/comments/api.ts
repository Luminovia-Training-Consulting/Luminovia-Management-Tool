/**
 * Resource-specific comments for jobs and course templates. Server context permissions, versions
 * and timestamp/ID cursors govern changes; merge overlapping pages without duplicates.
 */
import { z } from "zod";
import { isDatabasePermissionDenied } from "../../lib/database-errors";
import { infiniteQueryOptions, queryOptions } from "@tanstack/react-query";
import { throwPagedReadError } from "../../lib/paged-read";
import { db } from "../../lib/supabase";

/** The two explicitly supported comment resource types. */
export type CommentResource = "job" | "template";

/** Current server-checked write/moderation capabilities for one resource. */
export interface CommentContext {
  can_post: boolean;
  can_moderate: boolean;
}

/** Comment projection with version, withdrawal and explicitly disclosed moderation state. */
export interface ResourceComment {
  id: string;
  author_id: string;
  author_name: string;
  body: string;
  rating?: Rating | null;
  version: number;
  hidden: boolean;
  withdrawn: boolean;
  moderation_reason: string;
  created_at: string;
  updated_at: string;
  mine: boolean;
}

/** Stable history cursor when comments share creation timestamps. */
export interface CommentCursor {
  at: string;
  id: string;
}

/** Resource/actor-scoped cache keys for context permissions and comment history. */
export const commentKeys = {
  rating: (actor: string, kind: CommentResource, id: string) =>
    ["course-rating", actor, kind, id] as const,
  context: (actor: string, kind: CommentResource, id: string) =>
    ["comment-context", actor, kind, id] as const,
  list: (actor: string, kind: CommentResource, id: string) =>
    ["resource-comments", actor, kind, id] as const,
};

/** Load current permissions for this resource and do not automatically retry access denial. */
export const commentContextQuery = (
  actor: string,
  kind: CommentResource,
  id: string,
) =>
  queryOptions({
    queryKey: commentKeys.context(actor, kind, id),
    queryFn: async ({ signal }) => {
      const { data, error } = await db()
        .rpc("comment_context", { p_kind: kind, p_id: id })
        .abortSignal(signal);
      signal.throwIfAborted();
      if (error) throw error;
      return z
        .object({ can_post: z.boolean(), can_moderate: z.boolean() })
        .parse(data);
    },
    retry: (count, error) => !isDatabasePermissionDenied(error) && count < 2,
    refetchInterval: 15000,
  });
/** Read 40-comment pages using timestamp/ID cursors; stop automatic retries after access revocation. */
export const resourceCommentsQuery = (
  actor: string,
  kind: CommentResource,
  id: string,
) =>
  infiniteQueryOptions({
    queryKey: commentKeys.list(actor, kind, id),
    initialPageParam: null as CommentCursor | null,
    queryFn: async ({ pageParam, signal }) => {
      const { data, error, status } = await db()
        .rpc("resource_comments", {
          p_kind: kind,
          p_id: id,
          p_before_at: pageParam?.at ?? null,
          p_before_id: pageParam?.id ?? null,
          p_limit: 40,
        })
        .abortSignal(signal);
      signal.throwIfAborted();
      if (error) throwPagedReadError(error, status);
      return commentsSchema.parse(data);
    },
    // Timestamp plus ID stays stable when creation times coincide. Only a full page
    // can have a continuation; the caller merges any overlap.
    getNextPageParam: (page): CommentCursor | undefined => {
      const last = page.at(-1);
      return page.length === 40 && last
        ? { at: last.created_at, id: last.id }
        : undefined;
    },
    retry: (count, error) => !isDatabasePermissionDenied(error) && count < 2,
    refetchInterval: 15000,
  });

/** Map known version, rate and permission failures to existing UI keys. */
export function commentError(error: unknown) {
  const code =
    typeof error === "object" && error !== null && "code" in error
      ? error.code
      : "";
  return code === "40001"
    ? "conflict"
    : code === "54000"
      ? "rateLimit"
      : code === "42501"
        ? "denied"
        : "error";
}

export const scores = [1, 2, 3, 4, 5] as const;
const ratingSchema = z.union([
  z.literal(1),
  z.literal(2),
  z.literal(3),
  z.literal(4),
  z.literal(5),
]);
export type Rating = z.infer<typeof ratingSchema>;
const commentsSchema = z.array(
  z.object({
    id: z.string(),
    author_id: z.string(),
    author_name: z.string(),
    body: z.string(),
    rating: ratingSchema.nullish(),
    version: z.number().int(),
    hidden: z.boolean(),
    withdrawn: z.boolean(),
    moderation_reason: z.string(),
    created_at: z.string(),
    updated_at: z.string(),
    mine: z.boolean(),
  }),
);
const summary = z
  .object({
    count: z.number().int().min(0).max(50000),
    points: z.number().int().min(0),
  })
  .refine(({ count, points }) => points >= count && points <= 5 * count);
export const ratingQuery = (actor: string, kind: CommentResource, id: string) =>
  queryOptions({
    queryKey: commentKeys.rating(actor, kind, id),
    queryFn: async ({ signal }) => {
      const { data, error } = await db()
        .rpc("resource_comments", { p_kind: kind, p_id: id, p_summary: true })
        .abortSignal(signal);
      signal.throwIfAborted();
      if (error) throw error;
      return summary.parse(data);
    },
    retry: false,
    staleTime: 30000,
  });
