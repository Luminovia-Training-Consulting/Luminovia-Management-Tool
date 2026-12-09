/**
 * Bounded cursor-based reads of permitted administrative events. Interpret calendar dates in
 * their intended zone; the RPC enforces capability and the event allowlist.
 */
import { queryOptions } from "@tanstack/react-query";
import type { Session } from "@supabase/supabase-js";
import { DateTime } from "luxon";
import { z } from "zod";
import { db } from "../../lib/supabase";
import { validZone } from "../../lib/dates";
import { requireOnline } from "../../lib/online";
import { checkedMutationSession } from "../auth/mutation-session";

/** Deliberately reduced event projection without arbitrary payloads or confidential document contents. */
export interface AuditEvent {
  id: string;
  actor_name: string;
  action: string;
  resource_id: string | null;
  created_at: string;
  resource_kind?: string;
  changed_fields?: string[];
  payment?: { amount: string; currency: string };
}

/** Stable timestamp/ID position when several events share the same instant. */
export interface AuditCursor {
  at: string;
  id: string;
}

/** Authorized audit page with continuation, applied date window and allowed actions. */
export interface AuditPage {
  items: AuditEvent[];
  has_more: boolean;
  next_cursor: AuditCursor | null;
  from: string;
  to: string;
  actions: string[];
  can_clear?: boolean;
}

/** Applied audit filter; zone preserves the meaning of local calendar days. */
export interface AuditFilter {
  from: string;
  to: string;
  action: string;
  search: string;
  zone: string;
}

const auditInstant = z.iso.datetime({ offset: true });
const auditExport = z.object({
  format: z.literal("luminovia.audit.export"),
  version: z.literal(1),
  items: z
    .array(
      z.object({
        id: z.guid(),
        actor_name: z.string(),
        action: z.string(),
        resource_id: z.guid().nullable(),
        created_at: auditInstant,
        resource_kind: z.string().optional(),
        changed_fields: z.array(z.string()).optional(),
        payment: z
          .object({ amount: z.string(), currency: z.string() })
          .optional(),
      }),
    )
    .max(1000),
  from: auditInstant,
  to: auditInstant,
});

export class AuditExportTooLarge extends Error {}

/** Load the applied window through one read, pinned to the initiating native session. */
export async function exportAdministrationActivity({
  actor,
  expectedSession,
  filter,
}: {
  actor: string;
  expectedSession: Session | null;
  filter: AuditFilter;
}) {
  const { client, session } = await checkedMutationSession(
    actor,
    expectedSession,
  );
  const { data, error } = await client
    .rpc("export_admin_audit_events", {
      p_from: filter.from,
      p_to: filter.to,
      p_action: filter.action,
      p_search: filter.search,
    })
    .setHeader("Authorization", `Bearer ${session.access_token}`);
  if (error?.code === "54000") throw new AuditExportTooLarge();
  if (error) throw error;

  const result = auditExport.parse(data);
  if (
    Date.parse(result.from) !== Date.parse(filter.from) ||
    Date.parse(result.to) !== Date.parse(filter.to)
  )
    throw new Error("audit_export_window_changed");
  await checkedMutationSession(actor, session);
  return result;
}

/** Convert inclusive local calendar days into a half-open UTC window of at most 93 days. */
export function auditRange(from: string, to: string, zone: string) {
  if (
    !validZone(zone) ||
    !/^\d{4}-\d{2}-\d{2}$/.test(from) ||
    !/^\d{4}-\d{2}-\d{2}$/.test(to)
  )
    return null;
  const start = DateTime.fromISO(from, { zone }).startOf("day"),
    last = DateTime.fromISO(to, { zone }).startOf("day"),
    end = last.plus({ days: 1 }).startOf("day");
  if (
    !start.isValid ||
    !last.isValid ||
    start.toISODate() !== from ||
    last.toISODate() !== to ||
    end <= start ||
    end.diff(start, "days").days > 93
  )
    return null;
  return { from: start.toUTC().toISO()!, to: end.toUTC().toISO()! };
}

/** Scope all pages and filters to the actor so a server-confirmed clear can invalidate them together. */
export const auditEventsKey = (actor: string) =>
  ["admin-audit", actor] as const;

/** Read the administrative projection and keep cached data scoped to the actor and filter. */
export const auditEventsQuery = (
  actor: string,
  filter: AuditFilter,
  cursor: AuditCursor | null,
) =>
  queryOptions({
    queryKey: [...auditEventsKey(actor), filter, cursor],
    queryFn: async ({ signal }) => {
      requireOnline();
      const { data, error } = await db()
        .rpc("admin_audit_events", {
          p_from: filter.from,
          p_to: filter.to,
          p_action: filter.action,
          p_search: filter.search,
          p_before_at: cursor?.at ?? null,
          p_before_id: cursor?.id ?? null,
          p_limit: 40,
        })
        .abortSignal(signal);
      if (error) throw error;
      return data as AuditPage;
    },
    // No persisted cache or background history crawl. Access is rechecked by
    // PostgreSQL on every page, refresh and browser-focus refetch.
    staleTime: 0,
    retry: false,
  });

/** Clear the retained operational log using the current server-confirmed admin session. */
export async function clearAdministrationActivity() {
  requireOnline();
  const { data, error } = await db().rpc("clear_administration_activity", {
    p_confirm: true,
  });
  if (error) throw error;
  return data as { removed: number };
}
