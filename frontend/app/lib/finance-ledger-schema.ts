import { z } from 'zod'
import {
  accountingCurrency,
  accountingDecimal,
  accountingPageSchema,
} from '../../shared/finance/accounting-schema'
export * from '../../shared/finance/accounting-schema'

export type LedgerRow = z.infer<typeof accountingPageSchema>['items'][number]
export const intakeStatuses = ['pending', 'approved', 'rejected'] as const
export type IntakeStatus = (typeof intakeStatuses)[number]

export const intakeAgreementSchema = z.object({
  claim_id: z.uuid(),
  job_id: z.uuid(),
  title: z.string(),
  currency: accountingCurrency,
  accepted_charge: accountingDecimal,
})
export type IntakeAgreement = z.infer<typeof intakeAgreementSchema>

export const intakeRowSchema = z.strictObject({
  id: z.uuid(),
  organisation_id: z.uuid(),
  organisation_name: z.string(),
  number: z.string(),
  issued_on: z.iso.date(),
  due_on: z.iso.date(),
  currency: accountingCurrency,
  total_amount: accountingDecimal,
  accepted_amount: accountingDecimal,
  difference_reason: z.string().nullable(),
  review_reason: z.string().nullable(),
  document_id: z.uuid().nullable(),
  document_version_id: z.uuid().nullable(),
  pdf_name: z.string().nullable(),
  status: z.enum(intakeStatuses),
  version: z.number().int().positive(),
  submitted_at: z.iso.datetime({ offset: true }),
  reviewed_at: z.iso.datetime({ offset: true }).nullable(),
  invoice_id: z.uuid().nullable(),
  agreements: z.array(intakeAgreementSchema.omit({ currency: true })).max(50),
})
export type IntakeRow = z.infer<typeof intakeRowSchema>

const intakeCursorSchema = z.strictObject({
  submitted_at: z.iso.datetime({ offset: true }),
  id: z.uuid(),
})
export type IntakeCursor = z.infer<typeof intakeCursorSchema>
export const intakePageSchema = z.strictObject({
  items: z.array(intakeRowSchema).max(25),
  next_cursor: intakeCursorSchema.nullable(),
})

export type IntakeDecision = 'approve' | 'reject'

export type SettlementInvoice = Pick<
  LedgerRow,
  'kind' | 'id' | 'number' | 'currency' | 'recorded_total' | 'organisation_name' | 'payments'
>
