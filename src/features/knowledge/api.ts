/**
 * Actor-scoped forum and category queries. Thread metadata, posts and moderation reports
 * keep separate server projections and explicit refresh scopes.
 */
import { queryOptions, type QueryClient } from "@tanstack/react-query";
import { db } from "../../lib/supabase";
import type {
  ForumPost,
  ForumReport,
  ForumThread,
  KnowledgeAccess,
  KnowledgeCategory,
} from "./types";

/** Shared actor-scoped knowledge and forum cache prefixes for targeted revalidation. */
export const knowledgeKeys = {
  access: (actor: string) => ["knowledge-access", actor] as const,
  categories: (actor: string) =>
    ["knowledge-categories", actor, "forum"] as const,
  forum: (actor: string) => ["forum", actor] as const,
  forumList: (actor: string) => ["forum", actor, "list"] as const,
  forumThread: (actor: string) => ["forum", actor, "thread"] as const,
};
/** Read the knowledge_access server projection, propagate RPC errors and scope cached data to the actor and requested resource. */
export const knowledgeAccessQuery = (actor: string) =>
  queryOptions({
    queryKey: knowledgeKeys.access(actor),
    queryFn: async () => {
      const { data, error } = await db().rpc("knowledge_access");
      if (error) throw error;
      return data as KnowledgeAccess;
    },
    staleTime: 1000,
  });
/** Read the knowledge_categories server projection, propagate RPC errors and scope cached data to the actor and requested resource. */
export const categoriesQuery = (actor: string) =>
  queryOptions({
    queryKey: knowledgeKeys.categories(actor),
    queryFn: async () => {
      const { data, error } = await db().rpc("knowledge_categories", {
        p_kind: "forum",
      });
      if (error) throw error;
      return (data ?? []) as KnowledgeCategory[];
    },
  });
/** Read the forum_threads_list server projection, propagate RPC errors and scope cached data to the actor and requested resource. */
export const forumListQuery = (
  actor: string,
  search: string,
  category: string,
  archived: boolean,
) =>
  queryOptions({
    queryKey: [...knowledgeKeys.forumList(actor), search, category, archived],
    queryFn: async ({ signal }) => {
      const { data, error } = await db()
        .rpc("forum_threads_list", {
          p_search: search,
          p_category_id: category || null,
          p_include_archived: archived,
        })
        .abortSignal(signal);
      if (error) throw error;
      return (data ?? []) as ForumThread[];
    },
  });
/** Read the forum_thread server projection, propagate RPC errors and scope cached data to the actor and requested resource. */
export const forumThreadQuery = (actor: string, id: string) =>
  queryOptions({
    queryKey: [...knowledgeKeys.forumThread(actor), id],
    queryFn: async ({ signal }) => {
      const { data, error } = await db()
        .rpc("forum_thread", { p_id: id })
        .abortSignal(signal);
      if (error) throw error;
      return data as ForumThread | null;
    },
  });
/** Read the forum_posts server projection, propagate RPC errors and scope cached data to the actor and requested resource. */
export const forumPostsQuery = (actor: string, id: string) =>
  queryOptions({
    queryKey: [...knowledgeKeys.forum(actor), "posts", id],
    queryFn: async ({ signal }) => {
      const { data, error } = await db()
        .rpc("forum_posts", { p_thread_id: id })
        .abortSignal(signal);
      if (error) throw error;
      return (data ?? []) as ForumPost[];
    },
  });
/** Read the forum_reports server projection, propagate RPC errors and scope cached data to the actor and requested resource. */
export const forumReportsQuery = (actor: string) =>
  queryOptions({
    queryKey: [...knowledgeKeys.forum(actor), "reports"],
    queryFn: async () => {
      const { data, error } = await db().rpc("forum_reports");
      if (error) throw error;
      return (data ?? []) as ForumReport[];
    },
  });

/** Refresh list cards and thread headers without reloading post bodies or reports. */
export function refreshForumMetadata(
  client: QueryClient,
  actor: string,
  id?: string,
) {
  const threads = knowledgeKeys.forumThread(actor);
  return Promise.all([
    client.invalidateQueries({ queryKey: knowledgeKeys.forumList(actor) }),
    client.invalidateQueries({
      queryKey: id === undefined ? threads : [...threads, id],
    }),
  ]);
}

/** A changed revision refreshes bodies through the thread observer. Replayed writes can retain the same revision. */
export async function refreshForumPostWrite(
  client: QueryClient,
  actor: string,
  id: string,
) {
  const thread = forumThreadQuery(actor, id).queryKey;
  const before = client.getQueryData(thread)?.updated_at;
  await refreshForumMetadata(client, actor, id);
  const after = client.getQueryData(thread)?.updated_at;
  if (before === after) {
    await client.invalidateQueries({
      queryKey: forumPostsQuery(actor, id).queryKey,
      exact: true,
    });
  }
}
