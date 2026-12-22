import { z } from 'zod'
import type { NativeRpcArgs, NativeRpcName, RequestContext } from './scoped-rpc'
import { temporaryRpcFailure } from '../../shared/courses/course-json-context'
import { assertCurrent } from './portal-setup'
import type { ExchangeDiagnostic } from './exchange-errors'
import {
  platformPlanSchema,
  platformPlanResultSchema,
  platformTargetsSchema,
  type PlatformPlan,
  type PlatformPlanResult,
} from '../../shared/platform/contracts'
import { isLmsResource, platformResources } from '../../shared/platform/resources'

export const maxPlanBytes = 512 * 1024
export const actionLabels = {
  read: 'Lesen',
  create: 'Anlegen',
  update: 'Bearbeiten',
  archive: 'Archivieren',
  delete: 'Endgültig löschen',
} as const
export const sectionLabels = {
  courses: 'Kurse und Aufträge',
  directory: 'Verzeichnis',
  calendar: 'Kalender',
  platform: 'Plattform',
} as const
export type Reviewed = { document: PlatformPlan; id: string; result: PlatformPlanResult }
export type Target = z.infer<typeof platformTargetsSchema>['items'][number]
export function availableResources(lms: boolean) {
  return platformResources
    .filter((r) => lms || !isLmsResource(r.kind))
    .map((r) => ({ ...r, actions: r.actions.filter((a) => a !== 'delete' || r.kind === 'course_template') }))
}
const messages = {
  PLAN_SIZE: 'Eine Plattformdatei darf höchstens 512 KiB groß sein.',
  PLAN_ENCODING: 'Speichere die Datei als UTF-8-kodiertes JSON.',
  PLAN_INVALID_JSON: 'Die JSON-Syntax ist ungültig. Prüfe Klammern, Kommas und Anführungszeichen.',
  PLAN_MISMATCH: 'Die Antwort passt nicht zum geprüften Auftrag. Lade den aktuellen Stand erneut.',
  PLAN_LMS_DISABLED: 'Diese Aktion benötigt eine aktive Lernplattform.',
  PLAN_UNSUPPORTED: 'Diese Kombination aus Bereich und Aktion ist nicht freigegeben.',
  PLAN_CONFIRM:
    'Prüfe die Vorlage und gib DELETE erneut ein. Bei verknüpften Daten bleibt die Löschung gesperrt.',
  PLAN_READ_ONLY: 'Ein reiner Leseauftrag kann nicht gespeichert werden.',
  PLAN_EXPIRED: 'Die Anmeldung oder der Datenstand hat sich geändert. Prüfe den Auftrag erneut.',
} as const
class PlanIssue extends Error {
  constructor(
    readonly code: keyof typeof messages,
    readonly field?: string,
  ) {
    super(messages[code])
  }
}
export function planError(
  reason: unknown,
  stage: 'read' | 'preview' | 'apply' | 'search' | 'export',
): ExchangeDiagnostic {
  if (reason instanceof PlanIssue) return { code: reason.code, message: reason.message, path: reason.field }
  if (reason instanceof z.ZodError) {
    const issue = reason.issues[0]
    const path =
      issue?.path
        .filter(
          (p) =>
            typeof p === 'number' ||
            ['operations', 'kind', 'key', 'values', 'action', 'id', 'revision', 'version', 'format'].includes(
              String(p),
            ),
        )
        .join('.') || '$'
    return {
      code: 'PLAN_' + (issue?.code.toUpperCase() ?? 'INVALID'),
      path,
      message:
        stage === 'read'
          ? 'Prüfe das angegebene Feld im Plattformplan. Pro Datei sind 1 bis 25 eindeutige Schritte erlaubt.'
          : messages.PLAN_MISMATCH,
    }
  }
  const raw = z
    .object({ code: z.string().optional(), status: z.number().optional(), message: z.string().optional() })
    .safeParse(reason)
  const { code, status, message } = raw.success ? raw.data : {}
  const safeCode =
    code && /^(?:[0-9A-Z]{5}|PGRST\d{3})$/.test(code) ? code : 'PLAN_' + stage.toUpperCase() + '_FAILED'
  const text =
    message === 'platform_lms_off'
      ? messages.PLAN_LMS_DISABLED
      : status === 401 || message === 'session_changed'
        ? messages.PLAN_EXPIRED
        : status === 403 || code === '42501'
          ? 'Für diese Auswahl fehlen Rechte oder der Eintrag ist gesperrt.'
          : status === 409 || code === '40001'
            ? 'Der Datensatz wurde in der Zwischenzeit geändert. Lade die aktuelle Fassung und prüfe sie erneut.'
            : status === 413
              ? messages.PLAN_SIZE
              : status === 408 ||
                  status === 504 ||
                  (reason instanceof Error && reason.name === 'TimeoutError')
                ? 'Die Zeit für die Anfrage ist abgelaufen. Wiederhole denselben Auftrag mit derselben Import-ID.'
                : stage === 'apply'
                  ? 'Die Bestätigung fehlt. Wiederhole denselben Auftrag mit derselben Import-ID.'
                  : stage === 'search'
                    ? 'Die Suche konnte nicht abgeschlossen werden. Prüfe die Eingabe und versuche es erneut.'
                    : stage === 'export'
                      ? 'Die Datei konnte nicht erstellt werden. Prüfe die Größe und den verfügbaren Speicher.'
                      : 'Die Vorschau ist fehlgeschlagen. Prüfe Ziele, Pflichtfelder und Versionsangaben.'
  return { code: safeCode, status, message: text }
}
export async function planFile(file: File) {
  if (file.size > maxPlanBytes) throw new PlanIssue('PLAN_SIZE')
  const raw = await file.arrayBuffer()
  try {
    return new TextDecoder('utf-8', { fatal: true }).decode(raw)
  } catch {
    throw new PlanIssue('PLAN_ENCODING')
  }
}
export function parsePlan(source: string, lms: boolean) {
  if (source.length > maxPlanBytes || new TextEncoder().encode(source).length > maxPlanBytes)
    throw new PlanIssue('PLAN_SIZE')
  let value: unknown
  try {
    value = JSON.parse(source)
  } catch (error) {
    const match = error instanceof SyntaxError && /\bline (\d+) column (\d+)/.exec(error.message)
    throw new PlanIssue('PLAN_INVALID_JSON', match ? 'Zeile ' + match[1] + ', Spalte ' + match[2] : undefined)
  }
  const document = platformPlanSchema.parse(value)
  const resources = availableResources(lms)
  for (const [index, entry] of document.operations.entries()) {
    const path = 'operations.' + index
    if (!lms && isLmsResource(entry.kind)) throw new PlanIssue('PLAN_LMS_DISABLED', path + '.kind')
    if (!resources.find((r) => r.kind === entry.kind)?.actions.includes(entry.action))
      throw new PlanIssue('PLAN_UNSUPPORTED', path + '.action')
    if (entry.action === 'delete') {
      if (entry.values && Object.keys(entry.values).some((k) => k !== 'confirmation'))
        throw new PlanIssue('PLAN_CONFIRM', path + '.values')
      delete entry.values
    }
  }
  return document
}

export function checkedResult(doc: PlatformPlan, applied: boolean, raw: unknown) {
  const result = platformPlanResultSchema.parse(raw)
  if (result.applied !== applied || result.results.length !== doc.operations.length)
    throw new PlanIssue('PLAN_MISMATCH')
  for (const [i, row] of result.results.entries()) {
    const step = doc.operations[i]
    if (
      !step ||
      step.action !== row.action ||
      step.kind !== row.kind ||
      step.key !== row.key ||
      (step.id && row.id && step.id.toLowerCase() !== row.id.toLowerCase()) ||
      (step.action === 'delete' && step.id !== row.id)
    )
      throw new PlanIssue('PLAN_MISMATCH', 'operations.' + i)
  }
  return result
}
export function confirmedPlan(review: Reviewed, confirmation: string) {
  const { document, result } = review
  if (result.applied || !document.operations.some((op) => op.action !== 'read'))
    throw new PlanIssue('PLAN_READ_ONLY')
  checkedResult(document, false, result)
  const op = document.operations[0]
  if (op?.action !== 'delete') return document
  const row = result.results[0]
  if (
    op.kind !== 'course_template' ||
    !op.id ||
    document.operations.length !== 1 ||
    confirmation !== 'DELETE' ||
    !row?.revision ||
    row.values?.can_confirm !== true
  )
    throw new PlanIssue('PLAN_CONFIRM')
  return { ...document, operations: [{ ...op, revision: row.revision, values: { confirmation: 'DELETE' } }] }
}
type PlatformRpcName = Extract<NativeRpcName, 'platform_json_plan' | 'platform_json_targets'>
const planRetryDelaysMs = [500, 1500, 3000] as const

async function sleepWithSignal(ms: number, signal: AbortSignal) {
  signal.throwIfAborted()
  if (ms <= 0) return
  await new Promise<void>((resolve, reject) => {
    const timer = setTimeout(() => {
      signal.removeEventListener('abort', onAbort)
      resolve()
    }, ms)
    const onAbort = () => {
      clearTimeout(timer)
      reject(signal.reason ?? new DOMException('Aborted', 'AbortError'))
    }
    signal.addEventListener('abort', onAbort, { once: true })
  })
}

async function rpc<K extends PlatformRpcName>(ctx: RequestContext, name: K, args: NativeRpcArgs<K>) {
  const { client, session, signal } = ctx
  signal.throwIfAborted()
  await assertCurrent(client, session)
  signal.throwIfAborted()
  const { data, error, status } = await client
    .rpc(name, args)
    .setHeader('Authorization', 'Bearer ' + session.access_token)
    .abortSignal(signal)
  signal.throwIfAborted()
  if (error) throw { code: error.code, message: error.message, status }
  await assertCurrent(client, session)
  signal.throwIfAborted()
  return data as unknown
}
export async function executePlan(
  ctx: RequestContext,
  document: PlatformPlan,
  id: string,
  apply: boolean,
  retryDelaysMs: readonly number[] = planRetryDelaysMs,
) {
  const args: NativeRpcArgs<'platform_json_plan'> = {
    p_document: document as NativeRpcArgs<'platform_json_plan'>['p_document'],
    p_request_id: z.uuid().parse(id),
    p_apply: apply,
  }
  let raw: unknown
  for (let retry = 0; ; retry++) {
    try {
      raw = await rpc(ctx, 'platform_json_plan', args)
      break
    } catch (error) {
      ctx.signal.throwIfAborted()
      const delay = retryDelaysMs[retry]
      if (delay === undefined || !temporaryRpcFailure(error)) throw error
      await sleepWithSignal(delay, ctx.signal)
    }
  }
  return checkedResult(document, apply, raw)
}
export async function findTargets(ctx: RequestContext, kind: string, search: string, after: string | null) {
  const raw = await rpc(ctx, 'platform_json_targets', {
    p_kind: kind,
    p_query: search.trim() || null,
    p_after_id: after,
    p_limit: 20,
  })
  return platformTargetsSchema.parse(raw)
}
