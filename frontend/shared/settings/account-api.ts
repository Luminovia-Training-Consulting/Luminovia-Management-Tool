import { z } from "zod";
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
export { access, issued, token, scopeList };
