import { z } from 'zod'
import type { AdminContext } from './admin'
import { assertCurrent } from './portal-setup'
import { scopedRpc } from './scoped-rpc'
import { getNumberFormatter } from './format-cache'
import { abortSignalAny, abortSignalTimeout } from './abort-signal'

export const GOVERNANCE_TIMEOUT_MS = 20_000

const percentNumber = z.number().finite().min(0).max(100)

const commissionAccessSchema = z.object({
  can_manage_gross: z.boolean(),
  can_manage_client_memberships: z.boolean(),
  can_request: z.boolean(),
  policy_configured: z.boolean(),
  regular_lecturer_percent: percentNumber.nullish(),
  senior_lecturer_percent: percentNumber.nullish(),
  policy_version: z.int().nonnegative().optional(),
  can_manage_own_course_pricing: z.boolean().optional(),
})

const protectionSlotSchema = z.object({
  enabled: z.boolean(),
  version: z.int().nonnegative(),
})

const chatProtectionSchema = z.object({
  global: protectionSlotSchema.nullable(),
  company: protectionSlotSchema.nullable(),
  global_enforced: z.boolean(),
  can_write: z.boolean(),
})

export type CompensationPolicy = z.infer<typeof commissionAccessSchema>
export type ChatProtectionState = z.infer<typeof chatProtectionSchema>
export type GovernanceFailure = 'denied' | 'conflict' | 'invalid' | 'unavailable'

export type PercentValidation =
  | {
      ok: true
      regular: number
      senior: number
      regularCents: number
      seniorCents: number
    }
  | {
      ok: false
      message: string
    }

function withTimeout(ctx: AdminContext, signal?: AbortSignal): AdminContext {
  const timeout = abortSignalTimeout(GOVERNANCE_TIMEOUT_MS)
  const combined = signal
    ? abortSignalAny([ctx.signal, signal, timeout])
    : abortSignalAny([ctx.signal, timeout])
  return { ...ctx, signal: combined }
}

function parsePercentCents(raw: string | number): number | null {
  const text = (typeof raw === 'number' ? String(raw) : raw).trim().replace(',', '.')
  if (!/^\d{1,3}(?:\.\d{1,2})?$/.test(text)) return null
  const [wholeText = '0', fracText = ''] = text.split('.')
  const whole = Number.parseInt(wholeText, 10)
  const frac = Number.parseInt(fracText.padEnd(2, '0'), 10)
  const cents = whole * 100 + frac
  if (!Number.isSafeInteger(cents) || cents < 0 || cents > 10_000) return null
  return cents
}

export function formatPercentDe(value: number | null | undefined): string {
  if (value === null || value === undefined || !Number.isFinite(value)) return '–'
  return `${getNumberFormatter('de-DE', {
    minimumFractionDigits: Number.isInteger(value) ? 0 : 2,
    maximumFractionDigits: 2,
  }).format(value)} %`
}

export function formatPercentInput(value: number | null | undefined): string {
  if (value === null || value === undefined || !Number.isFinite(value)) return ''
  return getNumberFormatter('de-DE', {
    useGrouping: false,
    minimumFractionDigits: 0,
    maximumFractionDigits: 2,
  }).format(value)
}

export function validateCompensationDraft(
  regularRaw: string | number,
  seniorRaw: string | number,
): PercentValidation {
  const regularCents = parsePercentCents(regularRaw)
  if (regularCents === null) {
    return {
      ok: false,
      message:
        'Bitte einen gültigen Standard-Prozentsatz zwischen 0 und 100 (max. 2 Nachkommastellen) angeben.',
    }
  }
  const seniorCents = parsePercentCents(seniorRaw)
  if (seniorCents === null) {
    return {
      ok: false,
      message:
        'Bitte einen gültigen Senior-Prozentsatz zwischen 0 und 100 (max. 2 Nachkommastellen) angeben.',
    }
  }
  if (regularCents >= seniorCents) {
    return {
      ok: false,
      message: 'Der Anteil für Standard-Dozierende muss kleiner als der Anteil für Senior-Dozierende sein.',
    }
  }
  return {
    ok: true,
    regular: regularCents / 100,
    senior: seniorCents / 100,
    regularCents,
    seniorCents,
  }
}

export function governanceFailure(cause: unknown): GovernanceFailure {
  if (cause instanceof Error) {
    if (cause.message === 'denied') return 'denied'
    if (cause.message === 'changed') return 'conflict'
  }
  const shape = z
    .object({
      code: z.string().optional(),
      status: z.number().optional(),
      message: z.string().optional(),
    })
    .safeParse(cause).data
  if (
    shape?.code === '42501' ||
    shape?.code === 'PT403' ||
    shape?.status === 403 ||
    shape?.message === 'denied'
  ) {
    return 'denied'
  }
  if (
    shape?.code === '40001' ||
    shape?.code === '40P01' ||
    shape?.code === 'PT409' ||
    shape?.status === 409
  ) {
    return 'conflict'
  }
  if (
    shape?.code === '22P02' ||
    shape?.code === '23514' ||
    shape?.code === 'PT400' ||
    shape?.status === 400
  ) {
    return 'invalid'
  }
  return 'unavailable'
}

export function governanceErrorMessage(
  kind: GovernanceFailure,
  target: 'compensation' | 'chat-protection',
): string {
  if (kind === 'denied') {
    return target === 'compensation'
      ? 'Keine Berechtigung zum Ändern der Vergütungsstandards.'
      : 'Keine Berechtigung zum Ändern des globalen Kurschat-Schutzes.'
  }
  if (kind === 'conflict') {
    return 'Die Einstellung wurde zwischenzeitlich von anderer Seite geändert. Bitte lade den aktuellen Stand neu.'
  }
  if (kind === 'invalid') {
    return target === 'compensation'
      ? 'Ungültige Prozentsätze. Erlaubt ist 0 ≤ Standard < Senior ≤ 100 (max. 2 Nachkommastellen).'
      : 'Die Anfrage konnte nicht verarbeitet werden. Bitte prüfe den aktuellen Stand.'
  }
  return 'Änderung konnte nicht bestätigt werden. Bitte lade den aktuellen Stand neu.'
}

export async function readCompensationPolicy(
  ctx: AdminContext,
  signal?: AbortSignal,
): Promise<CompensationPolicy> {
  const scoped = withTimeout(ctx, signal)
  const raw = await scopedRpc(scoped, 'commission_access', {})
  const parsed = commissionAccessSchema.parse(raw)
  await assertCurrent(ctx.client, ctx.session)
  scoped.signal.throwIfAborted()
  return parsed
}

export async function saveCompensationPolicy(
  ctx: AdminContext,
  input: {
    regularPercent: number
    seniorPercent: number
    expectedVersion: number
  },
  signal?: AbortSignal,
): Promise<CompensationPolicy> {
  if (!Number.isInteger(input.expectedVersion) || input.expectedVersion < 0) {
    throw new Error('invalid')
  }
  const validated = validateCompensationDraft(input.regularPercent, input.seniorPercent)
  if (!validated.ok) throw new Error('invalid')
  const scoped = withTimeout(ctx, signal)
  const raw = await scopedRpc(scoped, 'configure_compensation_policy', {
    p_regular_percent: validated.regular,
    p_senior_percent: validated.senior,
    p_expected_version: input.expectedVersion,
  })
  const saved = commissionAccessSchema.parse(raw)
  if (
    !saved.can_manage_gross ||
    !saved.policy_configured ||
    saved.policy_version !== input.expectedVersion + 1
  ) {
    throw new Error('changed')
  }
  await assertCurrent(ctx.client, ctx.session)
  scoped.signal.throwIfAborted()
  return saved
}

export async function readGlobalChatProtection(
  ctx: AdminContext,
  signal?: AbortSignal,
): Promise<ChatProtectionState> {
  const scoped = withTimeout(ctx, signal)
  const raw = await scopedRpc(scoped, 'course_chat_protection', { p_run_id: null })
  const parsed = chatProtectionSchema.parse(raw)
  await assertCurrent(ctx.client, ctx.session)
  scoped.signal.throwIfAborted()
  return parsed
}

export async function saveGlobalChatProtection(
  ctx: AdminContext,
  input: {
    enabled: boolean
    expectedVersion: number
  },
  signal?: AbortSignal,
): Promise<ChatProtectionState> {
  if (!Number.isInteger(input.expectedVersion) || input.expectedVersion < 0) {
    throw new Error('invalid')
  }
  const scoped = withTimeout(ctx, signal)
  const raw = await scopedRpc(scoped, 'set_course_chat_protection', {
    p_run_id: null,
    p_global: true,
    p_enabled: input.enabled,
    p_expected_version: input.expectedVersion,
  })
  const saved = chatProtectionSchema.parse(raw)
  if (
    !saved.global ||
    saved.global.enabled !== input.enabled ||
    saved.global.version < input.expectedVersion
  ) {
    throw new Error('changed')
  }
  await assertCurrent(ctx.client, ctx.session)
  scoped.signal.throwIfAborted()
  return saved
}
