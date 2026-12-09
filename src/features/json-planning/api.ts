/** Session-bound JSON mutations. PostgreSQL owns authorization, validation and receipts. */
import type { Session } from "@supabase/supabase-js";
import { z } from "zod";
import { checkedMutationSession } from "../auth/mutation-session";
import {
  calendarReceiptSchema,
  calendarSnapshotSchema,
  catalogueSnapshotSchema,
  jobEditReceiptSchema,
  jobEditSnapshotSchema,
  readRecordPackage,
  type JsonCalendarPackage,
  type JsonCalendarScope,
  type JsonRecordKind,
  type JsonRecordPackage,
} from "./contracts";

function authorization(session: Session) {
  return `Bearer ${session.access_token}`;
}

/** Keep all RPCs bound to the identity that opened the planning dialog. */
async function connection(initial: Session) {
  return checkedMutationSession(initial.user.id, initial);
}

export async function readPlanningRecord(
  initial: Session,
  kind: JsonRecordKind,
  id: string,
) {
  const { client, session } = await connection(initial);
  if (kind === "job") {
    const { data, error } = await client
      .rpc("job_direct_edit_snapshot", { p_job_id: id })
      .setHeader("Authorization", authorization(session));
    if (error) throw error;
    await connection(initial);
    return { kind, data: jobEditSnapshotSchema.parse(data) } as const;
  }
  const { data, error } = await client
    .rpc("course_catalogue_json_read", { p_kind: kind, p_id: id })
    .setHeader("Authorization", authorization(session));
  if (error) throw error;
  await connection(initial);
  const snapshot = catalogueSnapshotSchema.parse(data);
  if (snapshot.kind !== kind || snapshot.id !== id)
    throw new Error("record_identity");
  return { kind, data: snapshot } as const;
}

export type PlanningRecord = Awaited<ReturnType<typeof readPlanningRecord>>;

export async function applyPlanningRecord(
  initial: Session,
  input: JsonRecordPackage,
  requestId: string,
) {
  const parsed = readRecordPackage(input);
  const { client, session } = await connection(initial);
  if (parsed.kind === "job") {
    const { data, error } = await client
      .rpc("apply_job_direct_edit", {
        p_job_id: parsed.target.id,
        p_expected_version: z.number().int().parse(parsed.target.revision),
        p_request_id: requestId,
        p_payload: parsed.changes,
        p_reason: parsed.reason || null,
      })
      .setHeader("Authorization", authorization(session));
    if (error) throw error;
    await connection(initial);
    return jobEditReceiptSchema.parse(data);
  }
  const { data, error } = await client
    .rpc("course_catalogue_json_apply", {
      p_kind: parsed.kind,
      p_id: parsed.target.id,
      p_revision: z.string().parse(parsed.target.revision),
      p_patch: parsed.changes,
      p_request_id: requestId,
    })
    .setHeader("Authorization", authorization(session));
  if (error) throw error;
  await connection(initial);
  return catalogueSnapshotSchema.parse(data);
}

export async function readPlanningCalendar(
  initial: Session,
  scope: JsonCalendarScope,
  from: string,
  to: string,
) {
  const { client, session } = await connection(initial);
  const { data, error } = await client
    .rpc("json_calendar_snapshot", {
      p_scope: scope,
      p_from: from,
      p_to: to,
    })
    .setHeader("Authorization", authorization(session));
  if (error) throw error;
  await connection(initial);
  return calendarSnapshotSchema.parse(data);
}

export async function applyPlanningCalendar(
  initial: Session,
  payload: JsonCalendarPackage,
  requestId: string,
) {
  const { client, session } = await connection(initial);
  const { data, error } = await client
    .rpc("apply_json_calendar_commands", {
      p_request_id: requestId,
      p_payload: payload,
    })
    .setHeader("Authorization", authorization(session));
  if (error) throw error;
  await connection(initial);
  return calendarReceiptSchema.parse(data);
}
