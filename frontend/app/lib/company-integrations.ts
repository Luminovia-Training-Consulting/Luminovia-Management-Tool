import { z } from 'zod'
import { companyAccess, type CompanyContext } from './company-directory'
import { scopedRpc } from './scoped-rpc'

const idSchema = z.uuid()
const instantSchema = z.iso.datetime({ offset: true })

export const integrationScopeSchema = z.enum(['courses.read', 'reports.read', 'enrolments.write'])
export type IntegrationScope = z.infer<typeof integrationScopeSchema>

export const INTEGRATION_SCOPE_LABELS: Record<IntegrationScope, string> = {
  'courses.read': 'Kurse lesen (courses.read)',
  'reports.read': 'Berichte lesen (reports.read)',
  'enrolments.write': 'Einschreibungen schreiben (enrolments.write)',
}

export const integrationKeySchema = z.object({
  id: idSchema,
  label: z.string(),
  created_at: instantSchema,
  expires_at: instantSchema.nullable(),
  revoked_at: instantSchema.nullable(),
  version: z.number().int(),
  last_used_at: instantSchema.nullable(),
  scope: integrationScopeSchema,
  webhook_eligible: z.boolean().optional(),
})
export type IntegrationKey = z.infer<typeof integrationKeySchema>

export const issuedKeySchema = z.object({
  id: idSchema,
  version: z.number().int(),
  credential: z.string(),
})
export type IssuedIntegrationKey = z.infer<typeof issuedKeySchema>

export const webhookDeliverySchema = z.object({
  id: idSchema,
  event_id: idSchema,
  event_type: z.string(),
  occurred_at: instantSchema,
  attempts: z.number().int().nonnegative(),
  state: z.string(),
})
export type WebhookDelivery = z.infer<typeof webhookDeliverySchema>

export const companyWebhookSchema = z.object({
  id: idSchema,
  active: z.boolean(),
  integration_label: z.string(),
  destination: z.string(),
  premium_events: z.boolean(),
  accounting_events: z.boolean().optional(),
  created_at: instantSchema,
  deliveries: z.array(webhookDeliverySchema),
})
export type CompanyWebhook = z.infer<typeof companyWebhookSchema>

export const issuedWebhookSchema = z.object({
  id: idSchema,
  signing_secret: z.string(),
})
export type IssuedCompanyWebhook = z.infer<typeof issuedWebhookSchema>

export const webhookDestinationSchema = z
  .string()
  .trim()
  .regex(/^[a-z][a-z0-9-]{0,39}$/)

function assertCompanyAccess(ctx: CompanyContext) {
  if (!companyAccess(ctx.permissions)) throw new Error('denied')
}

export function classifyIntegrationError(error: unknown): 'denied' | 'conflict' | 'invalid' | 'unavailable' {
  if (error instanceof z.ZodError) return 'invalid'
  if (error instanceof Error && ['denied', 'session_changed'].includes(error.message)) return 'denied'
  const code = error && typeof error === 'object' && 'code' in error ? String(error.code) : ''
  const status = error && typeof error === 'object' && 'status' in error ? Number(error.status) : 0
  if (code === '42501' || status === 401 || status === 403) return 'denied'
  if (code === '40001' || code === 'PT409' || status === 409) return 'conflict'
  if (code === '22023' || status === 400) return 'invalid'
  return 'unavailable'
}

export async function listIntegrationKeys(
  ctx: CompanyContext,
  organisationId: string,
): Promise<IntegrationKey[]> {
  assertCompanyAccess(ctx)
  const raw = await scopedRpc(ctx, 'company_integration_keys', {
    p_organisation_id: idSchema.parse(organisationId),
  })
  return z.array(integrationKeySchema).parse(raw)
}

export async function issueIntegrationKey(
  ctx: CompanyContext,
  params: {
    organisationId: string
    label: string
    expiresAt: string | null
    rotateId?: string | null
    expectedVersion?: number | null
  },
): Promise<IssuedIntegrationKey> {
  assertCompanyAccess(ctx)
  const label = z
    .string()
    .trim()
    .min(1)
    .max(120)
    .refine((value) => !value.includes('\0'))
    .parse(params.label)
  const raw = await scopedRpc(ctx, 'issue_company_integration_key', {
    p_organisation_id: idSchema.parse(params.organisationId),
    p_label: label,
    p_expires_at: params.expiresAt ? instantSchema.parse(params.expiresAt) : null,
    p_rotate_id: params.rotateId ? idSchema.parse(params.rotateId) : null,
    p_expected_version: params.expectedVersion ?? null,
  })
  return issuedKeySchema.parse(raw)
}

export async function issueScopedIntegrationKey(
  ctx: CompanyContext,
  params: {
    organisationId: string
    label: string
    scope: IntegrationScope
    expiresAt: string | null
    rotateId?: string | null
    expectedVersion?: number | null
  },
): Promise<IssuedIntegrationKey> {
  assertCompanyAccess(ctx)
  const label = z
    .string()
    .trim()
    .min(1)
    .max(120)
    .refine((value) => !value.includes('\0'))
    .parse(params.label)
  const raw = await scopedRpc(ctx, 'issue_scoped_company_integration_key', {
    p_organisation_id: idSchema.parse(params.organisationId),
    p_label: label,
    p_scope: integrationScopeSchema.parse(params.scope),
    p_expires_at: params.expiresAt ? instantSchema.parse(params.expiresAt) : null,
    p_rotate_id: params.rotateId ? idSchema.parse(params.rotateId) : null,
    p_expected_version: params.expectedVersion ?? null,
  })
  return issuedKeySchema.parse(raw)
}

export async function revokeIntegrationKey(
  ctx: CompanyContext,
  keyId: string,
  expectedVersion: number,
): Promise<void> {
  assertCompanyAccess(ctx)
  await scopedRpc(ctx, 'revoke_company_integration_key', {
    p_id: idSchema.parse(keyId),
    p_expected_version: z.number().int().positive().parse(expectedVersion),
  })
}

export async function listCompanyWebhooks(
  ctx: CompanyContext,
  organisationId: string,
): Promise<CompanyWebhook[]> {
  assertCompanyAccess(ctx)
  const raw = await scopedRpc(ctx, 'company_course_webhook_list', {
    p_organisation: idSchema.parse(organisationId),
  })
  return z.array(companyWebhookSchema).parse(raw)
}

export async function subscribeCourseWebhook(
  ctx: CompanyContext,
  params: {
    organisationId: string
    integrationId: string
    destination: string
    premiumEvents: boolean
  },
): Promise<IssuedCompanyWebhook> {
  assertCompanyAccess(ctx)
  const raw = await scopedRpc(ctx, 'company_course_webhook_subscribe', {
    p_organisation: idSchema.parse(params.organisationId),
    p_integration: idSchema.parse(params.integrationId),
    p_destination: webhookDestinationSchema.parse(params.destination),
    p_premium_events: params.premiumEvents,
  })
  return issuedWebhookSchema.parse(raw)
}

export async function subscribeAccountingWebhook(
  ctx: CompanyContext,
  params: {
    organisationId: string
    integrationId: string
    destination: string
  },
): Promise<IssuedCompanyWebhook> {
  assertCompanyAccess(ctx)
  const raw = await scopedRpc(ctx, 'company_accounting_webhook_subscribe', {
    p_organisation: idSchema.parse(params.organisationId),
    p_integration: idSchema.parse(params.integrationId),
    p_destination: webhookDestinationSchema.parse(params.destination),
  })
  return issuedWebhookSchema.parse(raw)
}

export async function revokeCompanyWebhook(
  ctx: CompanyContext,
  organisationId: string,
  subscriptionId: string,
): Promise<void> {
  assertCompanyAccess(ctx)
  await scopedRpc(ctx, 'company_course_webhook_revoke', {
    p_organisation: idSchema.parse(organisationId),
    p_subscription: idSchema.parse(subscriptionId),
  })
}
