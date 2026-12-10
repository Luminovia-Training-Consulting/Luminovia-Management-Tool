/** Native and browser invoice intake contracts reuse the same original-currency wire shape. */
import { z } from "zod";
import { accountingCurrency, accountingDecimal } from "./schema.ts";

export const intakeStatuses = ["pending", "approved", "rejected"] as const;
export type IntakeStatus = (typeof intakeStatuses)[number];

export const intakeAgreementSchema = z.object({
  claim_id: z.uuid(),
  job_id: z.uuid(),
  title: z.string(),
  currency: accountingCurrency,
  accepted_charge: accountingDecimal,
});
export type IntakeAgreement = z.infer<typeof intakeAgreementSchema>;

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
});
export type IntakeRow = z.infer<typeof intakeRowSchema>;

/** Eight exact native submission fields, without the local user-facing file envelope. */
export const intakePayloadSchema = z
  .strictObject({
    claim_ids: z
      .array(z.uuid())
      .min(1)
      .max(50)
      .refine((ids) => new Set(ids).size === ids.length),
    number: z
      .string()
      .trim()
      .min(1)
      .max(80)
      .regex(/^[^\p{Cc}]+$/u),
    issued_on: z.iso.date(),
    due_on: z.iso.date(),
    currency: accountingCurrency,
    total_amount: accountingDecimal.refine((value) => value !== "0.00"),
    document_version_id: z.uuid(),
    difference_reason: z.string().trim().max(1000),
  })
  .refine(({ issued_on, due_on }) => due_on >= issued_on);
export type IntakePayload = z.infer<typeof intakePayloadSchema>;

export const intakeCandidatesSchema = z.array(intakeAgreementSchema).max(200);
const intakeAgreementCursorSchema = z.strictObject({
  accepted_at: z.iso.datetime({ offset: true }),
  claim_id: z.uuid(),
});
export type IntakeAgreementCursor = z.infer<typeof intakeAgreementCursorSchema>;
export const intakeAgreementPageSchema = z.strictObject({
  items: z.array(intakeAgreementSchema).max(25),
  next_cursor: intakeAgreementCursorSchema.nullable(),
  selected: z.array(intakeAgreementSchema).max(50),
});
export const intakeListSchema = z.array(intakeRowSchema).max(100);

const intakeCursorSchema = z.strictObject({
  submitted_at: z.iso.datetime({ offset: true }),
  id: z.uuid(),
});
export type IntakeCursor = z.infer<typeof intakeCursorSchema>;
export const intakePageSchema = z.strictObject({
  items: z.array(intakeRowSchema).max(25),
  next_cursor: intakeCursorSchema.nullable(),
});

export type IntakeDecision = "approve" | "reject";
