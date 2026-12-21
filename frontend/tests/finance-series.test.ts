import { it, expect, vi } from 'vitest'
import { seriesOptions, seriesEarning, forecast, invoice, version, company } from './fixtures/finance'
import { readSeries, seriesCommand, sendSeries, type SeriesForm } from '../app/lib/finance-series'
import { financeForecast } from '../app/lib/finance-forecast'
import { invoiceMetadataTemplate, readInvoiceMetadata } from '../shared/finance/invoice-metadata'
import { spreadsheetXlsxTemplate } from '../shared/spreadsheet'
import { ZipReader, BlobReader, TextWriter } from '@zip.js/zip.js'
const form: SeriesForm = {
  action: 'approve',
  amount: '125,00',
  contract: version,
  due: '2026-03-20',
  target: '',
  document: '',
  number: '',
  note: 'Vertrag geprüft',
}
function manager(actor = company) {
  const request = vi
    .fn()
    .mockResolvedValueOnce(seriesOptions)
    .mockResolvedValueOnce({ entries: [], options: null })
    .mockResolvedValueOnce([seriesEarning])
  return readSeries(request, actor, 'staff', invoice)
}
it('pins approvals to the contract, claim and remaining ceiling using exact cents', async () => {
  const state = await manager()
  expect(seriesCommand(state, form)).toEqual({
    name: 'approve_invoice_series_entry',
    args: {
      p_claim_id: invoice,
      p_contract_id: version,
      p_kind: 'interim',
      p_amount: 125,
      p_due_on: form.due,
      p_note: form.note,
    },
    receipt: true,
  })
  for (const update of [
    { amount: '125.01' },
    { amount: '1.005' },
    { note: 'short' },
    { contract: company },
    { due: '2026-02-29' },
  ])
    expect(seriesCommand(state, { ...form, ...update })).toBeNull()
  state.options!.can_interim = false
  state.options!.can_final = true
  expect(seriesCommand(state, { ...form, amount: '24.99' })).toBeNull()
  expect(seriesCommand(state, { ...form, amount: '25.00' })).toMatchObject({
    args: { p_amount: 25, p_kind: 'final' },
  })
})
it('blocks altered approval terms before any write, even on a matching claim', async () => {
  const state = await manager()
  const request = vi
    .fn()
    .mockResolvedValueOnce({ ...seriesOptions, ceiling: 155 })
    .mockResolvedValueOnce({ entries: [], options: null })
    .mockResolvedValueOnce([seriesEarning])
  await expect(sendSeries(request, state, form, version)).rejects.toThrow('series_changed')
  expect(request).toHaveBeenCalledTimes(3)
  expect((await manager(version)).canCorrect).toBe(false)
})
it('rejects staff actions from a personal correction screen and binds exceptions to an approved record', async () => {
  const request = vi
    .fn()
    .mockResolvedValueOnce([])
    .mockResolvedValueOnce({ entries: [], options: null })
    .mockResolvedValueOnce([
      {
        id: version,
        claim_id: invoice,
        title: 'A',
        contract_version: 2,
        amount: 50,
        currency: 'EUR',
        due_on: form.due,
        approved_at: '2026-03-01T10:00:00Z',
      },
    ])
  const state = await readSeries(request, company, 'personal')
  expect(seriesCommand(state, form)).toBeNull()
  const input = {
    ...form,
    action: 'exception' as const,
    document: invoice,
    number: 'EXT-12',
    target: version,
  }
  expect(seriesCommand(state, input)).toMatchObject({
    name: 'submit_exception_invoice',
    args: {
      p_exception_id: version,
      p_number: 'EXT-12',
      p_document_version_id: invoice,
      p_issued_on: form.due,
    },
  })
  expect(seriesCommand(state, { ...input, target: company })).toBeNull()
})
it('forecasts use priced fees only and refresh permissions before releasing totals', async () => {
  const permissions = ['finance.manage', 'finance.gross.read', 'jobs.manage']
  const period = { from: forecast.from, until: forecast.until }
  const request = vi
    .fn()
    .mockResolvedValueOnce(forecast)
    .mockResolvedValueOnce(forecast)
    .mockResolvedValueOnce(['finance.manage', 'jobs.manage'])
  const confirmed = await financeForecast(request, period, 0, permissions)
  expect(confirmed.months[0]?.accepted_margin_known).toBe(50)
  expect(request).toHaveBeenCalledWith('finance_forecast', {
    p_from: forecast.from,
    p_until: forecast.until,
    p_pipeline_probability: 0,
    p_projection: 'browser_confirmed',
  })
  const redacted = await financeForecast(request, period, 0, permissions, true)
  expect(redacted.months[0]?.accepted_margin_known).toBeNull()
  expect(redacted.months[0]?.accepted_gross_known).toBeNull()
  expect(request).toHaveBeenLastCalledWith('get_my_permissions')
  await expect(financeForecast(request, period, 101, permissions)).rejects.toThrow('forecast_period')
})
it('parses only the strict local 32 KiB customer metadata format', async () => {
  const file = (data: unknown) => new File([JSON.stringify(data)], 'metadata.json')
  expect(await readInvoiceMetadata(file(invoiceMetadataTemplate))).toMatchObject({
    amount: '100.00',
    number: 'EXAMPLE-001',
  })
  for (const change of [
    { total_amount: '0.00' },
    { due_on: '2000-01-01' },
    { document_id: company },
    { number: 'X'.repeat(33000) },
  ]) {
    await expect(readInvoiceMetadata(file({ ...invoiceMetadataTemplate, ...change }))).rejects.toThrow()
  }
})
it('keeps spreadsheet formulas as literal text when generating learning exports', async () => {
  const blob = await spreadsheetXlsxTemplate(['course'], [['=2+2']], 'LMS')
  const archive = new ZipReader(new BlobReader(blob), { useWebWorkers: false })
  try {
    const sheet = (await archive.getEntries()).find((entry) => entry.filename === 'xl/worksheets/sheet1.xml')
    if (!sheet || sheet.directory) throw Error('missing worksheet')
    const text = await sheet.getData(new TextWriter())
    expect(text).toContain('=2+2')
    expect(text).not.toContain('<f>')
  } finally {
    await archive.close()
  }
})
