import { z } from 'zod'
import type { JsonValue } from '../../shared/generated/rust'
import { abortSignalAny, abortSignalTimeout } from './abort-signal'
import { documentEndpoint, saveBlob } from './document-download'
import { learningSubmissionMaxBytes } from './document-upload'
import { assertCurrent } from './portal-setup'
import { scopedRpc, type RequestContext } from './scoped-rpc'

const uuid = z.uuid()
const bodySchema = z.string()
const stageSchema = z.enum(['collecting', 'reviewing', 'released'])

export const peerRoundNumberSchema = z.number().int().min(1).max(999_999_999)
export const peerAttachmentSchema = z.strictObject({
  version_id: uuid,
  name: z.enum(['peer-attachment.pdf', 'peer-attachment.txt']),
})
const rubricLevelSchema = z.strictObject({
  label: bodySchema,
  points: z.number().int().min(0).max(1000),
})
const rubricCriterionSchema = z.strictObject({
  label: bodySchema,
  levels: z.array(rubricLevelSchema).min(2).max(8),
})
export const peerScoresSchema = z.array(rubricLevelSchema.shape.points).min(1).max(20)
const entrySchema = z.strictObject({
  body: bodySchema,
  revision: z.number().int().positive(),
  approved: z.boolean(),
  attachment: peerAttachmentSchema.nullable(),
})

export const peerFeedbackStateSchema = z.strictObject({
  assignment_rubric: z
    .strictObject({
      title: bodySchema,
      version: z.number().int().positive(),
      criteria: z.array(bodySchema).min(1).max(20),
    })
    .nullable(),
  scoring_rubric: z.array(rubricCriterionSchema).min(1).max(20).nullable(),
  available_assignments: z.array(
    z.strictObject({
      id: uuid,
      title: bodySchema,
      version: z.number().int().positive(),
    }),
  ),
  round_number: peerRoundNumberSchema.nullable(),
  rounds: z.array(
    z.strictObject({
      number: peerRoundNumberSchema,
      prompt: bodySchema,
      stage: stageSchema,
    }),
  ),
  prompt: bodySchema.nullable(),
  stage: stageSchema.nullable(),
  can_write: z.boolean(),
  can_moderate: z.boolean(),
  own_entry: entrySchema.nullable(),
  assignment: z
    .strictObject({
      body: bodySchema,
      feedback: bodySchema.nullable(),
      scores: peerScoresSchema.nullable(),
      attachment: peerAttachmentSchema.nullable(),
    })
    .nullable(),
  received: z
    .strictObject({
      feedback: bodySchema.nullable(),
      scores: peerScoresSchema.nullable(),
      dispute: bodySchema.nullable(),
      resolution: bodySchema.nullable(),
    })
    .nullable(),
  entries: z.array(entrySchema.extend({ id: uuid })).max(60),
  reviews: z
    .array(
      z.strictObject({
        id: uuid,
        feedback: bodySchema,
        scores: peerScoresSchema.nullable(),
        approved: z.boolean(),
        dispute: bodySchema.nullable(),
        resolution: bodySchema.nullable(),
      }),
    )
    .max(60),
})

export const peerAttachmentGrantSchema = z.object({
  version_id: uuid,
  size_bytes: z.number().int().positive().max(learningSubmissionMaxBytes),
  sha256: z.string().regex(/^[0-9a-f]{64}$/),
  name: z.enum(['peer-attachment.pdf', 'peer-attachment.txt']),
  mime_type: z.enum(['application/pdf', 'text/plain']),
})

export type PeerStage = z.infer<typeof stageSchema>
export type PeerAttachment = z.infer<typeof peerAttachmentSchema>
export type PeerFeedbackState = z.infer<typeof peerFeedbackStateSchema>
export type PeerAttachmentGrant = z.infer<typeof peerAttachmentGrantSchema>
export type PeerFeedbackAction =
  | 'open'
  | 'entry'
  | 'withdraw'
  | 'approve_entry'
  | 'start'
  | 'feedback'
  | 'approve_feedback'
  | 'release'
  | 'dispute'
  | 'resolve'

export type PeerFeedbackConfig = {
  supabaseUrl: string
  supabasePublishableKey: string
}

export type PeerFeedbackContext = {
  client: RequestContext['client']
  session: RequestContext['session']
  signal: AbortSignal
  permissions?: readonly string[]
  config?: PeerFeedbackConfig
}

export const peerStageLabels: Record<PeerStage, string> = {
  collecting: 'Beiträge',
  reviewing: 'Rückmeldungen',
  released: 'Veröffentlicht',
}

export const peerFeedbackLabels = {
  title: 'Peerfeedback',
  offline: 'Peerfeedback ist online verfügbar.',
  privacy:
    'Die Teilnahme ist freiwillig. Schreibe ohne Namen und andere persönliche Angaben. Das Lehrteam prüft die Beiträge und Rückmeldungen vor der Weitergabe. Peer-Punkte dienen der Rückmeldung.',
  attachmentHelp:
    'PDF oder Textdatei bis 10 MB. Entferne vor dem Hochladen Namen und andere persönliche Angaben, auch in den PDF-Dokumenteigenschaften.',
  invalidAttachment: 'Wähle eine PDF- oder Textdatei bis 10 MB.',
  conflict: 'Der Stand der Feedbackrunde hat sich geändert. Lade die aktuelle Ansicht.',
} as const

export function toPeerRequestContext(ctx: PeerFeedbackContext): RequestContext {
  return {
    client: ctx.client,
    session: ctx.session,
    signal: ctx.signal,
    permissions: ctx.permissions ?? [],
  }
}

export function isPeerFeedbackConflict(error: unknown): boolean {
  if (typeof error !== 'object' || error === null) return false
  const record = error as Record<string, unknown>
  return record.code === 'PT409' || record.code === '40001' || record.status === 409
}

export function isValidPeerAttachmentFile(file: Pick<File, 'name' | 'size'>): boolean {
  return file.size >= 1 && file.size <= learningSubmissionMaxBytes && /\.(pdf|txt)$/i.test(file.name)
}

export function nextPeerRoundNumber(
  state: Pick<PeerFeedbackState, 'rounds' | 'round_number'> | null | undefined,
  action: PeerFeedbackAction,
): number | undefined {
  if (action === 'open') return (state?.rounds[0]?.number ?? 0) + 1
  return state?.round_number ?? undefined
}

export function buildPeerFeedbackPayload(
  action: PeerFeedbackAction,
  round: number,
  input: Record<string, unknown> = {},
  attachmentVersion?: string | null,
): Record<string, unknown> {
  const validRound = peerRoundNumberSchema.parse(round)
  switch (action) {
    case 'open': {
      const payload: Record<string, unknown> = {
        round: validRound,
        body: z.string().trim().min(3).max(1000).parse(input.body),
      }
      if (input.assignment_id !== undefined && input.assignment_version !== undefined) {
        payload.assignment_id = uuid.parse(input.assignment_id)
        payload.assignment_version = z
          .number()
          .int()
          .positive()
          .max(999_999_999)
          .parse(input.assignment_version)
        if (input.scored === true) payload.scored = true
      }
      return payload
    }
    case 'entry': {
      const payload: Record<string, unknown> = {
        round: validRound,
        body: z.string().trim().min(3).max(2000).parse(input.body),
        revision: z.number().int().min(0).max(999_999_999).parse(input.revision),
      }
      if (attachmentVersion !== undefined) {
        payload.attachment_version = attachmentVersion === null ? null : uuid.parse(attachmentVersion)
      } else if (input.attachment_version !== undefined) {
        payload.attachment_version =
          input.attachment_version === null ? null : uuid.parse(input.attachment_version)
      }
      return payload
    }
    case 'withdraw':
      return {
        round: validRound,
        revision: z.number().int().min(0).max(999_999_999).parse(input.revision),
      }
    case 'approve_entry':
      return {
        round: validRound,
        id: uuid.parse(input.id),
        revision: z.number().int().min(0).max(999_999_999).parse(input.revision),
      }
    case 'start':
    case 'release':
      return { round: validRound }
    case 'feedback': {
      const payload: Record<string, unknown> = {
        round: validRound,
        body: z.string().trim().min(3).max(2000).parse(input.body),
      }
      if (input.scores !== undefined) {
        payload.scores = peerScoresSchema.parse(input.scores)
      }
      return payload
    }
    case 'approve_feedback':
      return {
        round: validRound,
        id: uuid.parse(input.id),
      }
    case 'dispute':
      return {
        round: validRound,
        body: z.string().trim().min(3).max(1000).parse(input.body),
      }
    case 'resolve':
      return {
        round: validRound,
        id: uuid.parse(input.id),
        body: z.string().trim().min(3).max(1000).parse(input.body),
        keep: z.boolean().parse(input.keep),
      }
  }
}

export function computePeerScoreSummary(
  rubric: PeerFeedbackState['scoring_rubric'],
  scores: PeerFeedbackState['assignment'] extends infer A
    ? A extends { scores: infer S }
      ? S
      : never
    : never,
): {
  earned: number
  maximum: number
  rows: Array<{ criterion: string; level: string; points: number }>
} | null {
  if (!rubric || !scores) return null
  const earned = scores.reduce((sum, score) => sum + score, 0)
  const maximum = rubric.reduce((sum, criterion) => sum + (criterion.levels.at(-1)?.points ?? 0), 0)
  const rows = rubric.map(({ label, levels }, index) => {
    const points = scores[index] ?? 0
    return {
      criterion: label,
      level: levels.find((item) => item.points === points)?.label ?? '–',
      points,
    }
  })
  return { earned, maximum, rows }
}

export async function loadPeerFeedback(
  ctx: RequestContext,
  runId: string,
  round?: number | null,
): Promise<PeerFeedbackState> {
  const raw = await scopedRpc(ctx, 'course_peer_feedback', {
    p_run_id: uuid.parse(runId),
    p_round_number: round !== null && round !== undefined ? peerRoundNumberSchema.parse(round) : null,
  })
  return peerFeedbackStateSchema.parse(raw)
}

export async function runPeerFeedbackAction(
  ctx: RequestContext,
  runId: string,
  action: PeerFeedbackAction,
  payload: Record<string, unknown>,
): Promise<true> {
  const raw = await scopedRpc(ctx, 'course_peer_feedback_action', {
    p_run_id: uuid.parse(runId),
    p_action: action,
    p_payload: payload as JsonValue,
  })
  if (raw !== true) throw new Error('unconfirmed_peer_feedback_command')
  return true
}

export async function loadPeerAttachmentGrant(
  ctx: RequestContext,
  runId: string,
  round: number,
  versionId: string,
): Promise<PeerAttachmentGrant> {
  const raw = await scopedRpc(ctx, 'course_peer_feedback_attachment', {
    p_run_id: uuid.parse(runId),
    p_round_number: peerRoundNumberSchema.parse(round),
    p_version_id: uuid.parse(versionId),
  })
  return peerAttachmentGrantSchema.parse(raw)
}

export async function uploadPeerFeedbackAttachment(
  ctx: PeerFeedbackContext,
  file: File,
  clientId: string,
): Promise<string> {
  if (!ctx.config) throw new Error('missing_upload_config')
  if (!isValidPeerAttachmentFile(file)) throw new Error('invalid_attachment')
  const signal = abortSignalAny([ctx.signal, abortSignalTimeout(400_000)])
  const endpoint = documentEndpoint(ctx.config.supabaseUrl)
  endpoint.searchParams.set('mode', 'portfolio-evidence')
  const form = new FormData()
  form.set('file', file)
  form.set('client_id', uuid.parse(clientId))
  await assertCurrent(ctx.client, ctx.session)
  signal.throwIfAborted()
  const response = await fetch(endpoint, {
    method: 'POST',
    cache: 'no-store',
    credentials: 'omit',
    redirect: 'error',
    signal,
    headers: {
      Authorization: 'Bearer ' + ctx.session.access_token,
      apikey: ctx.config.supabasePublishableKey,
    },
    body: form,
  })
  if (!response.ok) throw new Error(`HTTP ${response.status}`)
  const parsed = z
    .object({
      document: z.object({
        current_version_id: uuid,
        kind: z.literal('portfolio_evidence'),
        status: z.literal('clean'),
      }),
    })
    .parse(await response.json())
  await assertCurrent(ctx.client, ctx.session)
  signal.throwIfAborted()
  return parsed.document.current_version_id
}

export async function downloadPeerFeedbackAttachment(
  ctx: PeerFeedbackContext,
  runId: string,
  round: number,
  attachment: PeerAttachment,
): Promise<void> {
  if (!ctx.config) throw new Error('missing_download_config')
  const grant = await loadPeerAttachmentGrant(toPeerRequestContext(ctx), runId, round, attachment.version_id)
  const signal = abortSignalAny([ctx.signal, abortSignalTimeout(120_000)])
  const endpoint = documentEndpoint(ctx.config.supabaseUrl)
  endpoint.searchParams.set('mode', 'peer-feedback-download')
  await assertCurrent(ctx.client, ctx.session)
  signal.throwIfAborted()
  const response = await fetch(endpoint, {
    method: 'POST',
    cache: 'no-store',
    credentials: 'omit',
    redirect: 'error',
    signal,
    headers: {
      Authorization: 'Bearer ' + ctx.session.access_token,
      apikey: ctx.config.supabasePublishableKey,
      'Content-Type': 'application/json',
    },
    body: JSON.stringify({
      action: 'course_peer_feedback_download',
      run_id: uuid.parse(runId),
      round: peerRoundNumberSchema.parse(round),
      version_id: uuid.parse(attachment.version_id),
    }),
  })
  if (!response.ok || response.status !== 200 || !response.body) {
    throw new Error('download_unavailable')
  }
  const reader = response.body.getReader()
  const parts: BlobPart[] = []
  let size = 0
  for (;;) {
    const { done, value } = await reader.read()
    if (done) break
    size += value.byteLength
    if (size > grant.size_bytes) {
      await reader.cancel()
      throw new Error('download_size')
    }
    parts.push(value)
  }
  if (size !== grant.size_bytes) throw new Error('download_size')
  const blob = new Blob(parts, { type: grant.mime_type })
  const digest = new Uint8Array(await crypto.subtle.digest('SHA-256', await blob.arrayBuffer()))
  const hex = Array.from(digest, (byte) => byte.toString(16).padStart(2, '0')).join('')
  if (hex !== grant.sha256) throw new Error('download_mismatch')
  await assertCurrent(ctx.client, ctx.session)
  signal.throwIfAborted()
  saveBlob(blob, grant.name)
}
