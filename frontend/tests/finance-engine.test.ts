import { afterEach, describe, expect, it, vi } from 'vitest'
import { datevCsv } from '../app/lib/finance-csv'
import {
  CHART_OF_ACCOUNTS_STORAGE_KEY,
  accountMapping,
  buildDunningPayload,
  buildEinvoicePayload,
  buildSepaPayload,
  computeEinvoiceTotals,
  computeLineNetCents,
  computeTaxBreakdownCents,
  convertCentsViaSnapshot,
  createDunningDraft,
  createEinvoiceDraft,
  createSepaBatchDraft,
  downloadDunningNoticePdf,
  downloadEinvoiceDocument,
  downloadSepaBatchXml,
  downloadVerifiedCertificatePdf,
  evaluateDunningPreview,
  fetchEcbFxRates,
  formatAuAbn,
  formatCentsDe,
  isEuMemberState,
  isValidAuAbn,
  isValidEuVatId,
  normalizeAuAbn,
  parseEuroToCents,
  readStoredChartOfAccounts,
  reverseChargeLegalNotice,
  validateBic,
  validateIbanMod97,
  verifyCertificateToken,
  writeStoredChartOfAccounts,
  type FxRateSnapshot,
} from '../app/lib/finance-engine'

function installWindowStorageStub() {
  const store = new Map<string, string>()
  const localStorage = {
    getItem: (key: string) => store.get(key) ?? null,
    setItem: (key: string, value: string) => {
      store.set(key, String(value))
    },
    removeItem: (key: string) => {
      store.delete(key)
    },
    clear: () => store.clear(),
  }
  vi.stubGlobal('window', { localStorage })
  return localStorage
}

function installDownloadDomStub() {
  const clicked: { download: string; blob?: Blob }[] = []
  const origCreateObjectUrl = URL.createObjectURL
  const origRevokeObjectUrl = URL.revokeObjectURL
  const blobs: Blob[] = []
  URL.createObjectURL = vi.fn((blob: Blob | MediaSource) => {
    if (blob instanceof Blob) blobs.push(blob)
    return 'blob:test-url'
  })
  URL.revokeObjectURL = vi.fn()
  vi.stubGlobal('document', {
    createElement: (tag: string) => {
      if (tag.toLowerCase() !== 'a') throw new Error(`unexpected tag: ${tag}`)
      const el = {
        download: '',
        rel: '',
        href: '',
        click: () => {
          clicked.push({ download: el.download, blob: blobs.at(-1) })
        },
        remove: () => undefined,
      }
      return el
    },
    body: { append: () => undefined },
  })
  return {
    clicked,
    restore: () => {
      URL.createObjectURL = origCreateObjectUrl
      URL.revokeObjectURL = origRevokeObjectUrl
    },
  }
}

afterEach(() => {
  vi.unstubAllGlobals()
  vi.restoreAllMocks()
})

describe('SKR03/SKR04 account mapping and integer-cent tax calculation', () => {
  it('maps SKR03 and SKR04 accounts and BU keys identically to the Rust domain engine', () => {
    expect(accountMapping('skr03', 'customer_invoice', 'standard19')).toMatchObject({
      account: '8400',
      contraAccount: '10000',
      buKey: '3',
    })
    expect(accountMapping('skr04', 'customer_invoice', 'standard19')).toMatchObject({
      account: '4400',
      contraAccount: '10000',
      buKey: '3',
    })
    expect(accountMapping('skr03', 'customer_invoice', 'reduced7')).toMatchObject({
      account: '8300',
      buKey: '2',
    })
    expect(accountMapping('skr04', 'customer_invoice', 'education_exempt4_21')).toMatchObject({
      account: '4100',
      buKey: '',
    })
    expect(accountMapping('skr03', 'customer_invoice', 'reverse_charge13b')).toMatchObject({
      account: '8337',
      buKey: '40',
    })
    expect(accountMapping('skr04', 'customer_credit_note', 'standard19')).toMatchObject({
      account: '4736',
      buKey: '3',
    })
    expect(accountMapping('skr03', 'lecturer_invoice', 'standard19')).toMatchObject({
      account: '3100',
      contraAccount: '70000',
      buKey: '9',
    })
    expect(accountMapping('skr04', 'lecturer_invoice', 'reverse_charge13b')).toMatchObject({
      account: '5923',
      contraAccount: '70000',
      buKey: '40',
    })
    expect(accountMapping('skr03', 'expense_travel', 'standard19').account).toBe('4660')
    expect(accountMapping('skr04', 'expense_travel', 'standard19').account).toBe('6650')
    expect(accountMapping('skr03', 'expense_meals', 'standard19').account).toBe('4664')
    expect(accountMapping('skr04', 'expense_meals', 'standard19').account).toBe('6660')
    expect(accountMapping('skr03', 'expense_lodging', 'reduced7').account).toBe('4666')
    expect(accountMapping('skr04', 'expense_lodging', 'reduced7').account).toBe('6664')
    expect(accountMapping('skr03', 'expense_general', 'standard19').account).toBe('4980')
    expect(accountMapping('skr04', 'expense_general', 'standard19').account).toBe('6800')
    expect(accountMapping('skr03', 'bank', 'standard19').account).toBe('1200')
    expect(accountMapping('skr04', 'customer_payment', 'standard19').account).toBe('1800')
  })

  it('computes half-away-from-zero integer-cent VAT, § 13b, and § 4 Nr. 21 notices', () => {
    expect(computeTaxBreakdownCents(10_000, 'standard19')).toMatchObject({
      netCents: 10_000,
      vatCents: 1_900,
      grossCents: 11_900,
      en16931Category: 'S',
      legalNoticeDe: null,
    })
    expect(computeTaxBreakdownCents(50, 'standard19')).toMatchObject({ vatCents: 10, grossCents: 60 })
    expect(computeTaxBreakdownCents(-50, 'standard19')).toMatchObject({ vatCents: -10, grossCents: -60 })
    expect(computeTaxBreakdownCents(23, 'standard19').vatCents).toBe(4)
    expect(computeTaxBreakdownCents(24, 'standard19').vatCents).toBe(5)

    const edu = computeTaxBreakdownCents(50_000, 'education_exempt4_21')
    expect(edu.vatCents).toBe(0)
    expect(edu.en16931Category).toBe('E')
    expect(edu.exemptionReasonCode).toBe('VATEX-EU-132-1I')
    expect(edu.legalNoticeDe).toContain('§ 4 Nr. 21')

    const rc = computeTaxBreakdownCents(50_000, 'reverse_charge13b')
    expect(rc.vatCents).toBe(0)
    expect(rc.en16931Category).toBe('AE')
    expect(rc.exemptionReasonCode).toBe('VATEX-EU-AE')
    expect(rc.legalNoticeDe).toContain('§ 13b')

    const small = computeTaxBreakdownCents(12_345, 'small_business19')
    expect(small.en16931Category).toBe('E')
    expect(small.exemptionReasonCode).toBeNull()
    expect(small.legalNoticeDe).toBe('Kein Ausweis von Umsatzsteuer, da Kleinunternehmer gemäß § 19 UStG.')

    const exp = computeTaxBreakdownCents(12_345, 'zero_rated_export')
    expect(exp.en16931Category).toBe('G')
    expect(exp.exemptionReasonCode).toBe('VATEX-EU-G')

    expect(computeLineNetCents(333, 1500)).toBe(500)
    expect(computeEinvoiceTotals([{ unitPrice: '100,00', qty: '2', taxRule: 'standard19' }])).toMatchObject({
      netCents: 20_000,
      vatCents: 3_800,
      grossCents: 23_800,
    })
    const auRc = computeEinvoiceTotals(
      [{ unitPrice: '1000,00', qty: '1', taxRule: 'reverse_charge13b' }],
      'AU',
      'DE',
    )
    expect(auRc.notices[0]).toContain('§ 13b Abs. 2 Nr. 1')
    expect(auRc.notices[0]).toContain('Section 38-190(1) GST Act 1999')

    expect(isEuMemberState('de')).toBe(true)
    expect(isEuMemberState(' at ')).toBe(true)
    expect(isEuMemberState('AU')).toBe(false)
    expect(isEuMemberState('CH')).toBe(false)
    expect(isEuMemberState('GB')).toBe(false)

    expect(normalizeAuAbn('51 824 753 556')).toBe('51824753556')
    expect(normalizeAuAbn('ABN 51-824-753-556')).toBe('51824753556')
    expect(normalizeAuAbn(' abn: 51824753556 ')).toBe('51824753556')
    expect(formatAuAbn('ABN 51-824-753-556')).toBe('51 824 753 556')
    expect(isValidAuAbn('51 824 753 556')).toBe(true)
    expect(isValidAuAbn('51 824 753 557')).toBe(false)
    expect(isValidAuAbn('51 824 753 55')).toBe(false)
    expect(isValidAuAbn('51 824 753 5560')).toBe(false)
    expect(isValidAuAbn('ABN 5182475355A')).toBe(false)
    expect(formatAuAbn('51 824 753 557')).toBeNull()

    expect(reverseChargeLegalNotice('AU', 'DE').en).toContain('Section 38-190(1)')
    expect(reverseChargeLegalNotice('US', 'FR').de).not.toContain('Australien')
    expect(reverseChargeLegalNotice('AT', 'DE').de).toContain('§ 13b Abs. 1')
    expect(reverseChargeLegalNotice('DE', 'DE').de).toContain('§ 13b UStG')

    const defaultDraft = createEinvoiceDraft()
    expect(defaultDraft.sellerName).toBe('Luminovia Training & Consulting')
    defaultDraft.sellerContactName = 'Finance Desk'
    defaultDraft.sellerContactPhone = '+61 2 9000 0000'
    defaultDraft.sellerEmail = 'billing@luminovia.example'
    defaultDraft.buyerEmail = 'ap@kunde.example'
    const built = buildEinvoicePayload(defaultDraft, [
      {
        id: '1',
        description: 'Consulting',
        qty: '1',
        unitCode: 'C62',
        unitPrice: '100,00',
        taxRule: 'standard19',
      },
    ])
    expect(built.invoice.seller).toMatchObject({
      contact_name: 'Finance Desk',
      contact_phone: '+61 2 9000 0000',
      contact_email: 'billing@luminovia.example',
      email: 'billing@luminovia.example',
    })
    expect(built.invoice.buyer.email).toBe('ap@kunde.example')

    expect(parseEuroToCents('1.234,56')).toBe(123_456)
    expect(parseEuroToCents('1,234.56')).toBe(123_456)
    expect(parseEuroToCents('-49,5')).toBe(-4_950)
    expect(parseEuroToCents('abc')).toBeNull()
    expect(formatCentsDe(123_456, 'EUR')).toBe('1.234,56 EUR')
    expect(isValidEuVatId('DE123456789')).toBe(true)
    expect(isValidEuVatId('de123456789')).toBe(false)
  })
})

describe('DATEV SKR04, BU-Schlüssel, and FX export compatibility', () => {
  it('writes header code 04, BU key, and FX columns for SKR04 exports', () => {
    const csv = datevCsv(
      [
        {
          amount: '1080.00',
          debitCredit: 'S',
          currency: 'USD',
          exchangeRate: '1.080000',
          baseAmount: '1000.00',
          baseCurrency: 'EUR',
          documentDate: '2026-12-10',
          reference: 'RE-2026-404',
          bookingText: 'USD Seminar',
          taxRule: 'standard19',
        },
        {
          amount: '500.00',
          debitCredit: 'S',
          currency: 'EUR',
          documentDate: '2026-12-11',
          reference: 'RE-2026-405',
          bookingText: 'Reverse Charge',
          account: '10000',
          contraAccount: '4337',
          taxRule: 'reverse_charge13b',
        },
      ],
      { chartOfAccounts: 'skr04', description: 'SKR04 Test' },
    )
    const lines = csv
      .replace(/^\uFEFF/, '')
      .trimEnd()
      .split('\r\n')
    const header = lines[0]!.split(';')
    expect(header[26]).toBe('04')
    const row1 = lines[2]!.split(';')
    expect(row1).toHaveLength(125)
    expect(row1[3]).toBe('1,080000')
    expect(row1[4]).toBe('1000,00')
    expect(row1[5]).toBe('EUR')
    expect(row1[6]).toBe('10000')
    expect(row1[7]).toBe('4400')
    expect(row1[8]).toBe('3')
    const row2 = lines[3]!.split(';')
    expect(row2[6]).toBe('10000')
    expect(row2[7]).toBe('4337')
    expect(row2[8]).toBe('40')
  })
})

describe('IBAN mod-97 and BIC validation', () => {
  it('validates SEPA country lengths and checksums', () => {
    expect(validateIbanMod97('DE89 3704 0044 0532 0130 00')).toMatchObject({
      valid: true,
      normalized: 'DE89370400440532013000',
      countryCode: 'DE',
    })
    expect(validateIbanMod97('at61 1904 3002 3457 3201').valid).toBe(true)
    expect(validateIbanMod97('CH93 0076 2011 6238 5295 7').valid).toBe(true)
    expect(validateIbanMod97('FR14 2004 1010 0505 0001 3M02 606').valid).toBe(true)
    expect(validateIbanMod97('NL91 ABNA 0417 1643 00').valid).toBe(true)

    expect(validateIbanMod97('DE88 3704 0044 0532 0130 00').valid).toBe(false)
    expect(validateIbanMod97('DE89 3704 0044 0532 0130 0').valid).toBe(false)
    expect(validateIbanMod97('ZZ89 3704 0044 0532 0130 00').valid).toBe(false)
    expect(validateIbanMod97('DE89-3704-0044-0532-0130-00').valid).toBe(false)
  })

  it('validates 8- and 11-character BIC codes', () => {
    expect(validateBic('cobadeff')).toEqual({ valid: true, normalized: 'COBADEFF' })
    expect(validateBic('coba deff xxx')).toEqual({ valid: true, normalized: 'COBADEFFXXX' })
    expect(validateBic('COBAD1FF').valid).toBe(false)
    expect(validateBic('COBADEF').valid).toBe(false)
    expect(validateBic('COBADEFFXX').valid).toBe(false)
  })
})

describe('§ 288 BGB dunning preview math', () => {
  const base = {
    invoiceNumber: 'RE-2026-042',
    recipientName: 'Musterkunde GmbH',
    currency: 'EUR',
    principalCents: 100_000,
    dueDate: '2025-12-25',
    asOfDate: '2026-12-25',
    customerType: 'business' as const,
    includeB2bFlatFee: true,
  }

  it('matches Rust B2B and B2C Actual/365 calculations and 40 EUR flat fee rule', () => {
    const b2b = evaluateDunningPreview(base)
    expect(b2b.ok).toBe(true)
    if (!b2b.ok) return
    expect(b2b.assessment).toMatchObject({
      stage: 'stage3_final_notice',
      stageNumber: 3,
      overdueDays: 365,
      interestRateBps: 1027,
      interestCents: 10_270,
      dunningFeeCents: 1500,
      b2bFlatFeeCents: 4000,
      totalDueCents: 115_770,
      newDueDate: '2027-01-01',
    })

    const b2c = evaluateDunningPreview({ ...base, customerType: 'consumer', includeB2bFlatFee: true })
    expect(b2c.ok).toBe(true)
    if (!b2c.ok) return
    expect(b2c.assessment).toMatchObject({
      interestRateBps: 627,
      interestCents: 6_270,
      b2bFlatFeeCents: 0,
      totalDueCents: 107_770,
    })
  })

  it('handles stage boundaries, overrides, negative base rate, half-cent rounding, and non-overdue errors', () => {
    expect(evaluateDunningPreview({ ...base, dueDate: '2026-12-25' }).ok).toBe(false)
    expect(evaluateDunningPreview({ ...base, dueDate: '2026-12-26' }).ok).toBe(false)

    const cases = [
      ['2026-12-01', '2026-12-02', 'stage1_reminder', 0, '2026-12-16'],
      ['2026-12-01', '2026-12-15', 'stage1_reminder', 0, '2026-12-29'],
      ['2026-12-01', '2026-12-16', 'stage2_first_notice', 500, '2026-12-26'],
      ['2026-12-01', '2026-12-30', 'stage2_first_notice', 500, '2027-01-09'],
      ['2026-12-01', '2026-12-31', 'stage3_final_notice', 1500, '2027-01-07'],
    ] as const
    for (const [dueDate, asOfDate, stage, fee, newDueDate] of cases) {
      const res = evaluateDunningPreview({ ...base, dueDate, asOfDate })
      expect(res.ok).toBe(true)
      if (!res.ok) continue
      expect(res.assessment.stage).toBe(stage)
      expect(res.assessment.dunningFeeCents).toBe(fee)
      expect(res.assessment.newDueDate).toBe(newDueDate)
    }

    const zeroInt = evaluateDunningPreview({
      ...base,
      dueDate: '2026-12-01',
      asOfDate: '2026-12-05',
      customerType: 'consumer',
      baseRateBps: -500,
      stageOverride: 'stage2_first_notice',
      dunningFeeCents: 750,
      paymentGraceDays: 5,
    })
    expect(zeroInt.ok && zeroInt.assessment).toMatchObject({
      interestRateBps: 0,
      interestCents: 0,
      dunningFeeCents: 750,
      newDueDate: '2026-12-10',
    })

    const halfCent = evaluateDunningPreview({
      ...base,
      principalCents: 1_825_000,
      dueDate: '2026-01-01',
      asOfDate: '2026-01-02',
      customerType: 'consumer',
      baseRateBps: 101,
    })
    expect(halfCent.ok && halfCent.assessment.interestCents).toBe(301)
  })
})

describe('ECB-FX cross-rate conversion and local chart preference', () => {
  const snapshot: FxRateSnapshot = {
    base: 'EUR',
    as_of: '2026-12-01',
    source: 'cached_fallback',
    rates: {
      EUR: { currency: 'EUR', rate_micros: 1_000_000, rate_str: '1.000000' },
      USD: { currency: 'USD', rate_micros: 1_080_000, rate_str: '1.080000' },
      CHF: { currency: 'CHF', rate_micros: 940_000, rate_str: '0.940000' },
    },
  }

  it('converts currencies with symmetric half-away-from-zero BigInt math', () => {
    expect(convertCentsViaSnapshot(10_000, 'eur', 'usd', snapshot)?.outputCents).toBe(10_800)
    expect(convertCentsViaSnapshot(10_000, 'USD', 'EUR', snapshot)?.outputCents).toBe(9_259)
    expect(convertCentsViaSnapshot(10_000, 'USD', 'CHF', snapshot)?.outputCents).toBe(8_704)
    expect(convertCentsViaSnapshot(-10_000, 'USD', 'CHF', snapshot)?.outputCents).toBe(-8_704)
    expect(convertCentsViaSnapshot(100, 'USD', 'EUR', snapshot)?.outputCents).toBe(93)
    expect(convertCentsViaSnapshot(-100, 'USD', 'EUR', snapshot)?.outputCents).toBe(-93)
    expect(convertCentsViaSnapshot(100, 'ZZZ', 'EUR', snapshot)).toBeNull()
  })

  it('persists non-PII chart of accounts preference', () => {
    const localStorage = installWindowStorageStub()
    expect(readStoredChartOfAccounts()).toBe('skr03')
    writeStoredChartOfAccounts('skr04')
    expect(localStorage.getItem(CHART_OF_ACCOUNTS_STORAGE_KEY)).toBe('skr04')
    expect(readStoredChartOfAccounts()).toBe('skr04')
  })
})

describe('portal-api document engine HTTP helpers', () => {
  const baseUrl = 'https://portal.example'

  it('verifies public certificate tokens without sending Authorization headers', async () => {
    const fetchMock = vi.fn<typeof fetch>().mockResolvedValueOnce(
      new Response(
        JSON.stringify({
          valid: true,
          certificate_id: 'CERT-1',
          holder_name: 'Dr. Ada Lovelace',
          course_title: 'KI-Grundlagen',
          issuer_name: 'Luminovia GmbH',
          issued_on: '2026-01-10',
          expires_on: null,
          status: 'valid',
        }),
        { status: 200, headers: { 'content-type': 'application/json' } },
      ),
    )
    vi.stubGlobal('fetch', fetchMock)

    const okRes = await verifyCertificateToken({ baseUrl, token: 'lv1.abc.def' })
    expect(okRes.ok).toBe(true)
    if (okRes.ok) expect(okRes.data.certificate_id).toBe('CERT-1')
    const [reqUrl, reqInit] = fetchMock.mock.calls[0]!
    expect(String(reqUrl)).toBe(
      'https://portal.example/functions/v1/portal-api/v1/certificate_verify?token=lv1.abc.def',
    )
    expect((reqInit?.headers as Record<string, string>)?.Authorization).toBeUndefined()

    fetchMock.mockResolvedValueOnce(new Response('not found', { status: 404 }))
    const badRes = await verifyCertificateToken({ baseUrl, token: 'lv1.bad.sig' })
    expect(badRes.ok).toBe(false)
    if (!badRes.ok) expect(badRes.status).toBe(404)

    const emptyRes = await verifyCertificateToken({ baseUrl, token: '   ' })
    expect(emptyRes.ok).toBe(false)
  })

  it('downloads E-Rechnung, SEPA XML, dunning PDF, certificate PDF, and fetches ECB FX rates', async () => {
    const dom = installDownloadDomStub()
    try {
      const fetchMock = vi
        .fn<typeof fetch>()
        .mockResolvedValueOnce(
          new Response('<xml/>', { status: 200, headers: { 'content-type': 'application/xml' } }),
        )
        .mockResolvedValueOnce(
          new Response('<Document/>', { status: 200, headers: { 'content-type': 'application/xml' } }),
        )
        .mockResolvedValueOnce(
          new Response('%PDF-1.7', { status: 200, headers: { 'content-type': 'application/pdf' } }),
        )
        .mockResolvedValueOnce(
          new Response('%PDF-1.7', {
            status: 200,
            headers: { 'content-type': 'application/pdf', 'X-Certificate-Verify-Token': 'lv1.tok.sig' },
          }),
        )
        .mockResolvedValueOnce(
          new Response(
            JSON.stringify({
              base: 'EUR',
              as_of: '2026-12-25',
              source: 'ecb_live',
              rates: { EUR: { currency: 'EUR', rate_micros: 1_000_000, rate_str: '1.000000' } },
            }),
            { status: 200, headers: { 'content-type': 'application/json' } },
          ),
        )
      vi.stubGlobal('fetch', fetchMock)

      const eiDraft = createEinvoiceDraft()
      eiDraft.buyerName = 'Kunde GmbH'
      eiDraft.buyerRef = '04011000-12345-67'
      eiDraft.sellerVatId = 'DE123456789'
      await downloadEinvoiceDocument({
        baseUrl,
        accessToken: 'jwt-1',
        payload: buildEinvoicePayload(eiDraft, [
          {
            id: '1',
            description: 'Training',
            qty: '1',
            unitCode: 'C62',
            unitPrice: '100,00',
            taxRule: 'standard19',
          },
        ]),
      })
      expect(String(fetchMock.mock.calls[0]![0])).toContain('/invoice_e_document')
      expect(
        (fetchMock.mock.calls[0]![1]?.headers as Record<string, string> | undefined)?.Authorization,
      ).toBe('Bearer jwt-1')
      expect(dom.clicked[0]?.download).toBe('RE-2026-001-xrechnung.xml')

      const sepaDraft = createSepaBatchDraft()
      sepaDraft.debtorIban = 'DE89370400440532013000'
      await downloadSepaBatchXml({
        baseUrl,
        accessToken: 'jwt-1',
        batch: buildSepaPayload(sepaDraft, [
          {
            endToEndId: 'PAY-1',
            creditorName: 'Dozent A',
            creditorIban: 'AT611904300234573201',
            creditorBic: '',
            amount: '500,00',
            remittanceInfo: 'Honorar',
          },
        ]),
      })
      expect(String(fetchMock.mock.calls[1]![0])).toContain('/sepa_payout_xml')
      expect(dom.clicked[1]?.download.endsWith('.xml')).toBe(true)

      const dunDraft = createDunningDraft()
      dunDraft.recipient = 'Schuldner GmbH'
      dunDraft.amount = '250,00'
      await downloadDunningNoticePdf({
        baseUrl,
        accessToken: 'jwt-1',
        payload: buildDunningPayload(dunDraft),
      })
      expect(String(fetchMock.mock.calls[2]![0])).toContain('/dunning_notice_pdf')
      expect(dom.clicked[2]?.download).toBe('mahnung-RE-2026-001.pdf')

      const cert = await downloadVerifiedCertificatePdf({
        baseUrl,
        accessToken: 'jwt-1',
        payload: {
          certificate_id: 'CERT-42',
          holder_name: 'Ada',
          course_title: 'TS',
          issuer_name: 'Luminovia',
          issued_on: '2026-12-25',
          locale: 'de',
        },
      })
      expect(cert.verifyToken).toBe('lv1.tok.sig')
      expect(dom.clicked[3]?.download).toBe('zertifikat-CERT-42.pdf')

      const fx = await fetchEcbFxRates({ baseUrl, accessToken: 'jwt-1' })
      expect(fx.source).toBe('ecb_live')
    } finally {
      dom.restore()
    }
  })
})
