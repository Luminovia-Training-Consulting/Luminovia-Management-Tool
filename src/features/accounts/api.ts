import { companyDirectory } from "../../lib/session-directory";
import { nativeRead } from "../../lib/native-read";
/**
 * Typed accounts Edge HTTP adapter with paginated search. Actor IDs partition browser caches;
 * the Edge handler independently verifies the native JWT and current database permissions.
 */
import { queryOptions } from "@tanstack/react-query";
import { FunctionsHttpError, type Session } from "@supabase/supabase-js";
import { db } from "../../lib/supabase";
import { readDirectoryPages } from "../../lib/paged-read";
import { checkedMutationSession } from "../auth/mutation-session";

/** Supported business roles for validated forms; this list grants no assignment authority. */
export const accountRoles = [
  "admin",
  "management",
  "senior_lecturer",
  "lecturer",
  "client",
  "participant",
  "guest",
] as const;
/** Derive input roles from the role list; the server decides current assignment permission. */
export type AccountRole = (typeof accountRoles)[number];

/** Administrative account projection with activation, locale and server-provided roles. */
export interface AccountPerson {
  id: string;
  luminovia_user_id: string;
  display_name: string;
  email: string;
  active: boolean;
  locale: string;
  time_zone: string;
  roles: AccountRole[];
  can_assign_roles: boolean;
  can_change_active: boolean;
  can_resend_setup?: boolean;
}

/** Server-provided role capabilities; browser state never grants assignment authority. */
export interface AccountRoleCapability {
  role: AccountRole;
  permissions: string[];
  assignable: boolean;
}

/** Refresh current assignable roles under this actor's own cache scope. */
export const accountRoleCatalogQuery = (actor: string) =>
  queryOptions({
    queryKey: ["account-role-catalog", actor],
    queryFn: () => accountRequest<AccountRoleCapability[]>("roles"),
    staleTime: 0,
  });

/** Account creation, invitation and role editing use the same active-company picker. */
export const accountOrganisationsQuery = (actor: string) =>
  queryOptions({
    queryKey: ["account-organisations", actor],
    queryFn: async ({ signal }) => {
      const rows = await companyDirectory<{ id: string; name: string }>(
        { p_lookup: "companies", active: true },
        signal,
      );
      if (import.meta.env.PORTAL_STORAGE_ONLY || rows !== undefined)
        return rows!;
      return readDirectoryPages<{ id: string; name: string }>((from, to) =>
        db()
          .from("organisations")
          .select("id,name")
          .is("archived_at", null)
          .order("name")
          .order("id")
          .range(from, to)
          .abortSignal(signal),
      );
    },
  });

/** Read current company memberships through the authenticated portal policy. */
export async function accountMemberships(userId: string) {
  const rows = await nativeRead<{ organisation_id: string }[]>(
    "organisation_directory",
    { p_lookup: "memberships", user: userId },
  );
  if (import.meta.env.PORTAL_STORAGE_ONLY || rows !== undefined) return rows!;
  const { data, error } = await db()
    .from("client_organisation_memberships")
    .select("organisation_id")
    .eq("user_id", userId)
    .is("removed_at", null);
  if (error) throw error;
  return data as { organisation_id: string }[];
}

/** Account page with total count and the actual applied pagination bounds. */
export interface AccountList {
  items: AccountPerson[];
  total: number;
  limit: number;
  offset: number;
}

/** Call the accounts HTTP contract and propagate both transport and reported business errors. */
export async function accountRequest<T>(
  path: string,
  method: "GET" | "POST" | "PUT" | "PATCH" | "DELETE" = "GET",
  body?: Record<string, unknown>,
  signal?: AbortSignal,
  expectedSession?: Session,
): Promise<T> {
  const checked = expectedSession
    ? await checkedMutationSession(expectedSession.user.id, expectedSession)
    : null;
  signal?.throwIfAborted();
  const { data, error } = await (checked?.client ?? db()).functions.invoke(
    `accounts/v1/${path}`,
    {
      method,
      ...(body === undefined ? {} : { body }),
      ...(signal && { signal }),
      ...(checked && {
        headers: { Authorization: `Bearer ${checked.session.access_token}` },
      }),
    },
  );
  if (error) {
    let code = "service_unavailable";
    let status: number | undefined;
    if (error instanceof FunctionsHttpError) {
      if (typeof error.context?.status === "number")
        status = error.context.status;
      try {
        const payload = await error.context.clone().json();
        if (
          path === "invitations" &&
          method === "POST" &&
          ["failed", "throttled", "idempotency_conflict"].includes(
            payload?.status,
          )
        )
          return payload as T;
        if (payload?.status === "in_progress") code = "creation_in_progress";
        else if (payload?.status === "failed") code = "creation_failed";
        else if (typeof payload?.error === "string") code = payload.error;
      } catch {
        /* keep safe error */
      }
    }
    throw status === undefined
      ? new Error(code)
      : Object.assign(new Error(code), { status });
  }
  return data as T;
}

/** Fetch 25 accounts per page; previous results are placeholders only within the same actor identity. */
export const accountListQuery = (
  actor: string,
  search: string,
  offset: number,
) =>
  queryOptions<AccountList>({
    queryKey: ["accounts", actor, search, offset],
    // Keep the previous page visible while the same actor changes the search.
    // An actor change must never reuse another person's directory placeholder.
    placeholderData: (previous, query) =>
      query?.queryKey[1] === actor ? previous : undefined,
    queryFn: ({ signal }) =>
      accountRequest<AccountList>(
        `users?q=${encodeURIComponent(search)}&limit=25&offset=${offset}`,
        "GET",
        undefined,
        signal,
      ),
  });
