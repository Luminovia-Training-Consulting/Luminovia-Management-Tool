import { z } from 'zod'
import {
  invoiceSeriesOptionsSchema,
  invoiceSeriesRecordsSchema,
} from '../../shared/finance/invoice-series-schema'
import { invoiceSeriesCorrectionsSchema } from '../../shared/finance/invoice-series-correction-schema'
import { myInvoiceExceptionsSchema } from '../../shared/finance/invoice-exception-schema'
import { exactCents } from '../../shared/finance/exact-money'
import { parseEarnings, earningRequest } from './finance-details'
import type { FinanceRequest } from './finance-routes'
import type { FinanceMode } from './finance'

export async function readSeries(request: FinanceRequest, actor: string, mode: FinanceMode, claim?: string) {
  const staff = mode === 'staff'
  const selected = staff ? z.uuid().parse(claim) : null
  const [details, corrections, extra] = await Promise.all([
    staff
      ? request('invoice_series_options', { p_claim_id: selected })
      : request('invoice_series_records', { p_all: false }),
    request('invoice_series_corrections', { p_all: staff, p_claim_id: selected }),
    staff
      ? request('finance_earnings_snapshot', earningRequest('staff', selected))
      : request('my_invoice_exceptions'),
  ])
  const options = staff ? invoiceSeriesOptionsSchema.parse(details) : null
  const entries = options?.approvals ?? invoiceSeriesRecordsSchema.parse(details)
  const adjustments = invoiceSeriesCorrectionsSchema.parse(corrections)
  const earning = staff ? parseEarnings(extra, actor, 'staff', selected)[0] : undefined
  if (
    staff &&
    (!earning ||
      !options ||
      options.claim_id !== selected ||
      options.currency !== earning.currency ||
      entries.some((item) => item.claim_id !== selected || item.currency !== options.currency) ||
      adjustments.entries.some((item) => item.claim_id !== selected || item.currency !== options.currency) ||
      (adjustments.options &&
        (adjustments.options.claim_id !== selected || adjustments.options.currency !== options.currency)))
  )
    throw new Error('series_scope')
  if (!staff && adjustments.options !== null) throw new Error('series_scope')
  return {
    actor,
    staff,
    options,
    entries,
    adjustments,
    earning,
    canCorrect: !!earning && actor !== earning.lecturer_id,
    exceptions: staff ? [] : myInvoiceExceptionsSchema.parse(extra),
  }
}
export type SeriesData = Awaited<ReturnType<typeof readSeries>>
export type SeriesAction =
  | 'approve'
  | 'revoke'
  | 'propose'
  | 'acknowledge'
  | 'dispute'
  | 'withdraw'
  | 'repayment'
  | 'void'
  | 'submit'
  | 'exception'
export type SeriesForm = {
  action: SeriesAction
  target: string
  contract: string
  amount: string
  due: string
  note: string
  number: string
  document: string
}
export function seriesCommand(state: SeriesData, input: SeriesForm) {
  const { staff, options, adjustments, canCorrect } = state
  const { action, target, due, contract, document } = input
  const note = input.note.trim(),
    number = input.number.trim()
  const text = input.amount.trim().replace(',', '.')
  const cents = /^(0|[1-9]\d{0,9})(\.\d{1,2})?$/.test(text) ? exactCents(Number(text)) : null
  const day = z.iso.date().safeParse(due).success
  const valid = note.length >= 10 && note.length <= 1000
  const command = (name: string, args: Record<string, unknown>, receipt = false) => ({ name, args, receipt })
  if (action === 'submit' || action === 'exception') {
    if (
      staff ||
      !day ||
      !z.uuid().safeParse(document).success ||
      !number ||
      number.length > 80 ||
      Array.from(number).some((char) => char.charCodeAt(0) < 32)
    )
      return null
    const series = action === 'submit'
    if (
      series
        ? !state.entries.some((row) => row.id === target && row.state === 'ready')
        : !state.exceptions.some((row) => row.id === target)
    )
      return null
    return command(
      series ? 'submit_invoice_series_entry' : 'submit_exception_invoice',
      {
        p_document_version_id: document,
        p_number: number,
        p_issued_on: due,
        [series ? 'p_approval_id' : 'p_exception_id']: target,
      },
      true,
    )
  }
  if (action === 'approve' || action === 'propose') {
    const rules = action === 'approve' ? options : adjustments.options
    if (
      !staff ||
      !rules ||
      !day ||
      !valid ||
      cents === null ||
      !rules.contracts.some((item) => item.id === contract)
    )
      return null
    const ceiling = exactCents(rules.ceiling),
      credited = exactCents(rules.credited)
    if (ceiling === null || credited === null || cents > ceiling) return null
    const args = { p_claim_id: rules.claim_id, p_contract_id: contract, p_due_on: due, p_note: note }
    if (action === 'propose') {
      if (!canCorrect || !adjustments.options?.can_propose || cents >= credited) return null
      return command('propose_invoice_series_correction', { ...args, p_reviewed_total: cents / 100 }, true)
    }
    if (
      !options ||
      !cents ||
      (!options.can_interim && !options.can_final) ||
      (options.can_interim ? cents > ceiling - credited : cents < credited)
    )
      return null
    return command(
      'approve_invoice_series_entry',
      { ...args, p_kind: options.can_interim ? 'interim' : 'final', p_amount: cents / 100 },
      true,
    )
  }
  if (
    action === 'revoke' &&
    staff &&
    valid &&
    state.entries.some((row) => row.id === target && (row.state === 'ready' || row.state === 'stale'))
  )
    return command('revoke_invoice_series_entry', { p_approval_id: target, p_note: note })
  if (
    action === 'void' &&
    staff &&
    canCorrect &&
    valid &&
    adjustments.entries.some((item) =>
      item.repayments.some((entry) => entry.id === target && !entry.voided_at),
    )
  )
    return command('void_invoice_series_repayment', { p_repayment_id: target, p_note: note })
  const item = adjustments.entries.find((entry) => entry.id === target)
  if (!item) return null
  if (!staff && item.state === 'proposed') {
    if (action === 'acknowledge')
      return command('acknowledge_invoice_series_correction', { p_correction_id: target })
    if (action === 'dispute' && valid)
      return command('dispute_invoice_series_correction', { p_correction_id: target, p_note: note })
  }
  if (staff && canCorrect) {
    if (action === 'withdraw' && valid && item.state !== 'withdrawn' && item.repaid === 0)
      return command('withdraw_invoice_series_correction', { p_correction_id: target, p_note: note })
    if (
      action === 'repayment' &&
      item.state === 'acknowledged' &&
      day &&
      cents &&
      cents <= (exactCents(item.outstanding) ?? 0) &&
      note.length >= 3 &&
      note.length <= 200
    )
      return command(
        'record_invoice_series_repayment',
        { p_correction_id: target, p_amount: cents / 100, p_received_on: due, p_reference: note },
        true,
      )
  }
  return null
}
export async function sendSeries(request: FinanceRequest, state: SeriesData, input: SeriesForm, key: string) {
  const command = seriesCommand(state, input)
  if (!command) throw new Error('series_invalid')
  const latest = await readSeries(
    request,
    state.actor,
    state.staff ? 'staff' : 'personal',
    state.options?.claim_id,
  )
  if (JSON.stringify(latest) !== JSON.stringify(state) || !seriesCommand(latest, input))
    throw new Error('series_changed')
  const response = await request(command.name, {
    ...command.args,
    ...(command.receipt ? { p_client_id: z.uuid().parse(key) } : {}),
  })
  if (command.receipt) z.uuid().parse(response)
}
