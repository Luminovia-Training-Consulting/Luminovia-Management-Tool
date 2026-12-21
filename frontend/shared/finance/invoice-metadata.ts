import { z } from 'zod'
const format = 'luminovia.invoice-metadata/1'
const invoiceMetadata = z
  .strictObject({
    schema_version: z.literal(format),
    number: z
      .string()
      .trim()
      .min(1)
      .max(80)
      .regex(/^[^\p{Cc}]+$/u),
    issued_on: z.iso.date(),
    due_on: z.iso.date(),
    total_amount: z.string().regex(/^(0|[1-9][0-9]{0,9})\.[0-9]{2}$/),
    difference_reason: z.string().trim().max(1000).optional(),
  })
  .refine(({ issued_on, due_on, total_amount }) => due_on >= issued_on && total_amount !== '0.00')

type Metadata = z.infer<typeof invoiceMetadata>

export const invoiceMetadataTemplate: Metadata = {
  schema_version: format,
  number: 'EXAMPLE-001',
  issued_on: '2027-01-05',
  due_on: '2027-02-05',
  total_amount: '100.00',
}

export async function readInvoiceMetadata(file: File) {
  if (!file.name.toLowerCase().endsWith('.json') || !file.size || file.size > 32768)
    throw new Error('invoice_metadata_file')
  const data = invoiceMetadata.parse(JSON.parse(await file.text()))
  return {
    number: data.number,
    issued: data.issued_on,
    due: data.due_on,
    amount: data.total_amount,
    reason: data.difference_reason ?? '',
  }
}
