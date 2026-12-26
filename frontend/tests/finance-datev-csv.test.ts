import { describe, expect, it } from 'vitest'
import { datevCsv } from '../app/lib/finance-csv'

describe('DATEV Buchungsstapel CSV export', () => {
  it('formats EXTF header, German decimal comma, DDMM dates, and neutralizes formulas', () => {
    const csv = datevCsv(
      [
        {
          amount: '1234.56',
          debitCredit: 'S',
          currency: 'EUR',
          documentDate: '2026-12-24',
          reference: 'RE-2026-001',
          bookingText: '=SUM(A1:A2); Seminargebühr "Pro"',
          account: '8400',
          contraAccount: '10000',
        },
        {
          amount: -49.5,
          debitCredit: 'H',
          currency: 'eur',
          documentDate: '2026-01-05',
          reference: 'GS-1',
          bookingText: 'Korrektur',
        },
      ],
      {
        consultantNumber: '12345',
        clientNumber: '67890',
        fiscalYearStart: '2026-01-01',
        periodStart: '2026-12-01',
        periodEnd: '2026-12-31',
        description: 'Dezember 2026',
      },
    )
    expect(csv.startsWith('\uFEFFEXTF;700;21;Buchungsstapel;12;')).toBe(true)
    expect(csv).toContain(';12345;67890;20260101;4;20261201;20261231;Dezember 2026;')
    expect(csv).toContain('Umsatz (ohne Soll/Haben-Kz);Soll/Haben-Kennzeichen;WKZ Umsatz;')
    expect(csv).toContain('1234,56;S;EUR;;;;8400;10000;;2412;RE-2026-001;;;')
    expect(csv).toContain('"\'=SUM(A1:A2); Seminargebühr ""Pro"""')
    expect(csv).toContain('49,50;H;EUR;;;;10000;8400;;0501;GS-1;;;Korrektur')
    const splitCsvFields = (line: string): string[] => {
      const fields: string[] = []
      let current = ''
      let inQuotes = false
      for (let i = 0; i < line.length; i++) {
        const ch = line[i]!
        if (inQuotes) {
          if (ch === '"' && line[i + 1] === '"') {
            current += '"'
            i++
          } else if (ch === '"') {
            inQuotes = false
          } else {
            current += ch
          }
        } else if (ch === '"') {
          inQuotes = true
        } else if (ch === ';') {
          fields.push(current)
          current = ''
        } else {
          current += ch
        }
      }
      fields.push(current)
      return fields
    }
    const lines = csv
      .replace(/^\uFEFF/, '')
      .trimEnd()
      .split('\r\n')
    expect(lines).toHaveLength(4)
    const headerFields = splitCsvFields(lines[0]!)
    expect(headerFields).toHaveLength(31)
    expect(headerFields[21]).toBe('EUR')
    expect(headerFields[26]).toBe('03')
    expect(splitCsvFields(lines[1]!)).toHaveLength(125)
    expect(splitCsvFields(lines[2]!)).toHaveLength(125)
    expect(splitCsvFields(lines[3]!)).toHaveLength(125)
  })

  it('derives batch currency (blank for mixed) and fiscal/period bounds from row dates', () => {
    const usdCsv = datevCsv([
      {
        amount: ' 250,00 ',
        debitCredit: 'S',
        currency: 'usd',
        documentDate: '2025-11-15',
        reference: 'INV-USD',
        bookingText: 'USD Invoice',
        account: '10000',
        contraAccount: '8400',
      },
    ])
    const usdLines = usdCsv
      .replace(/^\uFEFF/, '')
      .trimEnd()
      .split('\r\n')
    const usdHeader = usdLines[0]!.split(';')
    expect(usdHeader[12]).toBe('20250101')
    expect(usdHeader[14]).toBe('20251115')
    expect(usdHeader[15]).toBe('20251115')
    expect(usdHeader[21]).toBe('USD')
    expect(usdLines[2]!.startsWith('250,00;S;USD;;;;10000;8400;;1511;INV-USD;;;USD Invoice;')).toBe(true)

    const mixedCsv = datevCsv(
      [
        {
          amount: 100,
          debitCredit: 'S',
          currency: 'EUR',
          documentDate: '2026-03-01',
          bookingText: 'EUR item',
          account: '3100',
          contraAccount: '70000',
        },
        {
          amount: 80,
          debitCredit: 'S',
          currency: 'CHF',
          documentDate: '2026-04-10',
          bookingText: 'CHF item',
          account: '4660',
          contraAccount: '70000',
        },
      ],
      { periodStart: '2026-04-30', periodEnd: '2026-03-01' },
    )
    const mixedLines = mixedCsv
      .replace(/^\uFEFF/, '')
      .trimEnd()
      .split('\r\n')
    const mixedHeader = mixedLines[0]!.split(';')
    expect(mixedHeader[14]).toBe('20260301')
    expect(mixedHeader[15]).toBe('20260430')
    expect(mixedHeader[21]).toBe('')
    expect(mixedLines[2]!.startsWith('100,00;S;EUR;')).toBe(true)
    expect(mixedLines[3]!.startsWith('80,00;S;CHF;')).toBe(true)
  })

  it('emits Vorsteuer BU-Schlüssel 9 for expense rows and Umsatzsteuer 3 for revenue rows in SKR04', () => {
    const csv = datevCsv(
      [
        {
          amount: '1190.00',
          debitCredit: 'S',
          currency: 'EUR',
          documentDate: '2026-12-15',
          reference: 'RE-2026-100',
          bookingText: 'Kundenrechnung Seminar',
          account: '10000',
          contraAccount: '4400',
          bookingCategory: 'revenue',
          taxRule: 'standard19',
        },
        {
          amount: '595.00',
          debitCredit: 'S',
          currency: 'EUR',
          documentDate: '2026-12-16',
          reference: 'GS-DOZ-01',
          bookingText: 'Dozentengutschrift',
          account: '5900',
          contraAccount: '70000',
          bookingCategory: 'expense',
          taxRule: 'standard19',
        },
        {
          amount: '238.00',
          debitCredit: 'S',
          currency: 'EUR',
          documentDate: '2026-12-17',
          reference: 'ER-DOZ-02',
          bookingText: 'Fremdleistung Default-Konten',
          bookingCategory: 'expense',
          taxRule: 'standard19',
        },
      ],
      { chartOfAccounts: 'skr04', description: 'SKR04 Vorsteuer Test' },
    )
    const lines = csv
      .replace(/^\uFEFF/, '')
      .trimEnd()
      .split('\r\n')
    expect(lines).toHaveLength(5)
    const revenueFields = lines[2]!.split(';')
    expect(revenueFields[6]).toBe('10000')
    expect(revenueFields[7]).toBe('4400')
    expect(revenueFields[8]).toBe('3')

    const expenseFields = lines[3]!.split(';')
    expect(expenseFields[6]).toBe('5900')
    expect(expenseFields[7]).toBe('70000')
    expect(expenseFields[8]).toBe('9')

    const defaultedExpenseFields = lines[4]!.split(';')
    expect(defaultedExpenseFields[6]).toBe('5900')
    expect(defaultedExpenseFields[7]).toBe('70000')
    expect(defaultedExpenseFields[8]).toBe('9')
  })

  it('sets bookingCategory via skr04DatevRows for outgoing revenue and incoming expense invoices', async () => {
    const { skr04DatevRows } = await import('../app/lib/finance-engine')
    const sample = [
      {
        number: 'INV-1',
        user_name: 'Muster GmbH',
        currency: 'EUR',
        total_amount: 1190,
        status: 'open',
        issued_on: '2026-12-20',
      },
    ]
    const outgoing = skr04DatevRows(sample, true)
    expect(outgoing[0]?.bookingCategory).toBe('revenue')
    const outgoingRow = datevCsv(outgoing, { chartOfAccounts: 'skr04' })
      .replace(/^\uFEFF/, '')
      .trimEnd()
      .split('\r\n')[2]!
      .split(';')
    expect(outgoingRow[6]).toBe('10000')
    expect(outgoingRow[7]).toBe('4400')
    expect(outgoingRow[8]).toBe('3')

    const incoming = skr04DatevRows(sample, false)
    expect(incoming[0]?.bookingCategory).toBe('expense')
    const incomingRow = datevCsv(incoming, { chartOfAccounts: 'skr04' })
      .replace(/^\uFEFF/, '')
      .trimEnd()
      .split('\r\n')[2]!
      .split(';')
    expect(incomingRow[6]).toBe('5900')
    expect(incomingRow[7]).toBe('70000')
    expect(incomingRow[8]).toBe('9')
  })
})
