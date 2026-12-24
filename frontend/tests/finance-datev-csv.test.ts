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
    expect(csv).toContain('49,50;H;EUR;;;;8400;10000;;0501;GS-1;;;Korrektur')
  })
})
