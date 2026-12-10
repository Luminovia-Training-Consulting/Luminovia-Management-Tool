/** Runtime-checked account token administration RPCs. The issue result is never a query value. */
import { queryOptions } from "@tanstack/react-query";
import { z } from "zod";
import { db } from "../../lib/supabase";
import { requireOnline } from "../../lib/online";

/** Scope names understood by the dedicated planning gateway. */
export const accountApiScopes = ["planning.read", "planning.write"] as const;
export type AccountApiScope = (typeof accountApiScopes)[number];

const scopeList = z
  .array(z.enum(accountApiScopes))
  .max(accountApiScopes.length);
const instant = z.iso.datetime({ offset: true });
const token = z.object({
  id: z.uuid(),
  label: z.string(),
  scopes: scopeList,
  created_at: instant,
  expires_at: instant,
  last_used_at: instant.nullable(),
  revoked_at: instant.nullable(),
});
const access = z.object({
  eligible: z.boolean(),
  scopes: scopeList,
  tokens: z.array(token),
});
const issued = z.object({
  token,
  credential: z.string().regex(/^lvp_[0-9a-f-]{36}_[0-9a-f]{64}$/),
});

/** Scope the server list to the current administrator and the exact target account. */
export function accountApiAccessQuery(actorId: string, userId: string) {
  return queryOptions({
    queryKey: ["account-api-access", actorId, userId] as const,
    queryFn: async ({ signal }) => {
      requireOnline();
      const { data, error } = await db()
        .rpc("account_api_access", { p_user_id: userId })
        .abortSignal(signal);
      if (error) throw error;
      return access.parse(data);
    },
    staleTime: 0,
  });
}

/** Replace the usable account scopes. The database revokes tokens with removed scopes. */
export async function saveAccountApiScopes(
  userId: string,
  scopes: AccountApiScope[],
  expectedScopes: AccountApiScope[],
) {
  requireOnline();
  const { data, error } = await db().rpc("set_account_api_access", {
    p_user_id: userId,
    p_scopes: scopes,
    p_expected_scopes: expectedScopes,
  });
  if (error) throw error;
  return access.parse(data);
}

/** Ask the server for one new finite credential for the chosen account and granted scopes. */
export async function issueAccountApiToken(
  userId: string,
  label: string,
  scopes: AccountApiScope[],
  days: number,
) {
  requireOnline();
  const { data, error } = await db().rpc("issue_account_api_token", {
    p_user_id: userId,
    p_label: label,
    p_scopes: scopes,
    p_days: days,
  });
  if (error) throw error;
  return issued.parse(data);
}

/** Revoke the exact token attached to the target account. Repeated revocations are safe. */
export async function revokeAccountApiToken(userId: string, tokenId: string) {
  requireOnline();
  const { data, error } = await db().rpc("revoke_account_api_token", {
    p_user_id: userId,
    p_token_id: tokenId,
  });
  if (error) throw error;
  return token.parse(data);
}
