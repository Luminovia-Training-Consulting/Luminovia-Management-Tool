import { computed, reactive, ref, shallowRef } from 'vue'
import { saveBlob } from './document-download'
import { formatErrorWithRequestId, recordErrorRequestId } from './request-correlation'
import { readStorage, writeStorage } from './storage'

export type ChartOfAccounts = 'skr03' | 'skr04'

export type TaxRule =
  | 'standard19'
  | 'reduced7'
  | 'education_exempt4_21'
  | 'reverse_charge13b'
  | 'small_business19'
  | 'zero_rated_export'

export type BookingCategory =
  | 'customer_invoice'
  | 'customer_credit_note'
  | 'customer_payment'
  | 'lecturer_invoice'
  | 'expense_travel'
  | 'expense_meals'
  | 'expense_lodging'
  | 'expense_general'
  | 'bank'

export type DunningStage = 'stage1_reminder' | 'stage2_first_notice' | 'stage3_final_notice'
export type DunningCustomerType = 'business' | 'consumer'
export type FinanceEngineTab = 'einvoice' | 'sepa' | 'dunning' | 'accounting'

export interface FinanceEngineInvoiceSeed {
  number: string
  recipientName: string
  currency: string
  amountCents: number
  issuedOn: string
  dueOn: string
  iban?: string
  bic?: string
}

export interface TaxRuleMeta {
  rule: TaxRule
  rateBps: number
  labelDe: string
  labelEn: string
  en16931Category: 'S' | 'E' | 'AE' | 'G'
  exemptionReasonCode: string | null
  legalNoticeDe: string | null
  legalNoticeEn: string | null
}

export interface TaxBreakdown {
  netCents: number
  vatCents: number
  grossCents: number
  rateBps: number
  en16931Category: 'S' | 'E' | 'AE' | 'G'
  exemptionReasonCode: string | null
  legalNoticeDe: string | null
  legalNoticeEn: string | null
}

export interface AccountMapping {
  account: string
  contraAccount: string
  buKey: string
  label: string
}

export interface IbanValidationResult {
  valid: boolean
  normalized: string
  countryCode: string
  reason?: string
}

export interface BicValidationResult {
  valid: boolean
  normalized: string
  reason?: string
}

export interface DunningPreviewInput {
  invoiceNumber: string
  recipientName: string
  currency: string
  principalCents: number
  dueDate: string
  asOfDate: string
  customerType: DunningCustomerType
  stageOverride?: DunningStage | null
  baseRateBps?: number | null
  dunningFeeCents?: number | null
  includeB2bFlatFee: boolean
  paymentGraceDays?: number | null
}

export interface DunningAssessmentPreview {
  stage: DunningStage
  stageNumber: 1 | 2 | 3
  stageLabelDe: string
  overdueDays: number
  newDueDate: string
  principalCents: number
  interestRateBps: number
  interestCents: number
  dunningFeeCents: number
  b2bFlatFeeCents: number
  totalDueCents: number
}

export type DunningPreviewResult =
  | { ok: true; assessment: DunningAssessmentPreview }
  | { ok: false; error: string }

export interface FxRate {
  currency: string
  rate_micros: number
  rate_str: string
}

export interface FxRateSnapshot {
  base: string
  as_of: string
  source: 'ecb_live' | 'cached_fallback'
  rates: Record<string, FxRate>
}

export interface FxConversionResult {
  from: string
  to: string
  inputCents: number
  outputCents: number
  asOf: string
  source: FxRateSnapshot['source']
  fromRateMicros: number
  toRateMicros: number
}

export interface EinvoicePartyPayload {
  name: string
  street: string
  postal_code: string
  city: string
  country_code: string
  vat_id?: string | null
  tax_number?: string | null
  iban?: string | null
  bic?: string | null
  email?: string | null
  contact_name?: string | null
  contact_phone?: string | null
  contact_email?: string | null
  account_number?: string | null
}

export interface EinvoiceLinePayload {
  id: string
  description: string
  quantity_milli: number
  unit_code: string
  unit_price_cents: number
  tax_rule: TaxRule
}

export interface EinvoiceInvoicePayload {
  invoice_number: string
  type_code: '380' | '381'
  issue_date: string
  due_date: string
  delivery_date?: string | null
  currency: string
  buyer_reference?: string | null
  seller: EinvoicePartyPayload
  buyer: EinvoicePartyPayload
  lines: EinvoiceLinePayload[]
  payment_terms?: string | null
  notes?: string | null
}

export interface BrandOverridePayload {
  name?: string
  tagline?: string
  accent_hex?: string
  footer_note?: string
}

export interface EinvoiceRequestPayload {
  format: 'xrechnung' | 'zugferd'
  invoice: EinvoiceInvoicePayload
  brand?: BrandOverridePayload
  bank_lines?: string[]
}

export interface SepaTransferPayload {
  end_to_end_id: string
  creditor_name: string
  creditor_iban: string
  creditor_bic?: string | null
  amount_cents: number
  remittance_info: string
}

export interface SepaPayoutBatchPayload {
  message_id: string
  creation_date_time: string
  requested_execution_date: string
  debtor_name: string
  debtor_iban: string
  debtor_bic?: string | null
  batch_booking: boolean
  transfers: SepaTransferPayload[]
}

export interface DunningInputPayload {
  invoice_number: string
  recipient_name: string
  currency: string
  principal_cents: number
  due_date: string
  as_of_date: string
  customer_type: DunningCustomerType
  stage_override?: DunningStage | null
  base_rate_bps?: number | null
  dunning_fee_cents?: number | null
  include_b2b_flat_fee: boolean
  payment_grace_days?: number | null
}

export interface DunningRequestPayload {
  dunning: DunningInputPayload
  bank_lines?: string[]
  brand?: BrandOverridePayload
}

export interface CertificatePdfPayload {
  certificate_id: string
  holder_name: string
  course_title: string
  hours_label?: string | null
  issuer_name: string
  issued_on: string
  expires_on?: string | null
  locale: 'de' | 'en'
  brand?: BrandOverridePayload
}

export interface CertificateVerifyResult {
  valid: boolean
  certificate_id: string
  holder_name: string
  course_title: string
  issuer_name: string
  issued_on: string
  expires_on: string | null
  status: 'valid' | 'expired'
}

export const CHART_OF_ACCOUNTS_STORAGE_KEY = 'luminovia.chart_of_accounts'
export const DEFAULT_BASE_RATE_BPS = 127
export const MIN_BASE_RATE_BPS = -500
export const MAX_BASE_RATE_BPS = 2000
export const B2B_FLAT_FEE_CENTS = 4000

const NOTICE_EDU_DE = 'Steuerfreie Bildungsleistung gemäß § 4 Nr. 21 UStG.'
const NOTICE_EDU_EN = 'VAT-exempt educational service pursuant to Section 4 No. 21 German VAT Act (UStG).'
const NOTICE_RC_DE = 'Steuerschuldnerschaft des Leistungsempfängers (Reverse Charge gemäß § 13b UStG).'
const NOTICE_RC_EN =
  'Reverse charge: VAT liability transferred to the recipient pursuant to Section 13b German VAT Act (UStG).'
const NOTICE_RC_AU_EU_DE =
  'Steuerschuldnerschaft des Leistungsempfängers gemäß § 13b Abs. 2 Nr. 1 i. V. m. § 13b Abs. 5 UStG (Drittland-Leistungserbringer). GST-freier Dienstleistungsexport aus Australien gem. Section 38-190(1) GST Act 1999.'
const NOTICE_RC_AU_EU_EN =
  'Reverse charge: VAT liability transfers to the recipient pursuant to Section 13b(2) No. 1 and (5) German VAT Act (UStG, third-country supplier). GST-free export of services from Australia under Section 38-190(1) A New Tax System (Goods and Services Tax) Act 1999 (Cth).'
const NOTICE_RC_THIRD_EU_DE =
  'Steuerschuldnerschaft des Leistungsempfängers gemäß § 13b Abs. 2 Nr. 1 i. V. m. § 13b Abs. 5 UStG (im Drittland ansässiger Unternehmer).'
const NOTICE_RC_THIRD_EU_EN =
  'Reverse charge: VAT liability transfers to the recipient pursuant to Section 13b(2) No. 1 and (5) German VAT Act (UStG, third-country supplier).'
const NOTICE_RC_INTRA_EU_DE =
  'Steuerschuldnerschaft des Leistungsempfängers gemäß § 13b Abs. 1 i. V. m. § 13b Abs. 5 UStG (innergemeinschaftliche sonstige Leistung / Reverse Charge).'
const NOTICE_RC_INTRA_EU_EN =
  'Reverse charge: VAT liability transfers to the recipient pursuant to Section 13b(1) and (5) German VAT Act (UStG) / Art. 196 EU VAT Directive.'
const NOTICE_SMALL_DE = 'Kein Ausweis von Umsatzsteuer, da Kleinunternehmer gemäß § 19 UStG.'
const NOTICE_SMALL_EN = 'No VAT charged pursuant to Section 19 German VAT Act (small business regulation).'
const NOTICE_EXPORT_DE = 'Steuerfreie Ausfuhrlieferung / Leistung in ein Drittland gemäß § 4 Nr. 1a UStG.'
const NOTICE_EXPORT_EN =
  'Zero-rated export supply outside the EU pursuant to Section 4 No. 1a German VAT Act (UStG).'

export const TAX_RULES: Record<TaxRule, TaxRuleMeta> = {
  standard19: {
    rule: 'standard19',
    rateBps: 1900,
    labelDe: 'Regelsteuersatz 19 % USt',
    labelEn: 'Standard rate 19% VAT',
    en16931Category: 'S',
    exemptionReasonCode: null,
    legalNoticeDe: null,
    legalNoticeEn: null,
  },
  reduced7: {
    rule: 'reduced7',
    rateBps: 700,
    labelDe: 'Ermäßigter Satz 7 % USt',
    labelEn: 'Reduced rate 7% VAT',
    en16931Category: 'S',
    exemptionReasonCode: null,
    legalNoticeDe: null,
    legalNoticeEn: null,
  },
  education_exempt4_21: {
    rule: 'education_exempt4_21',
    rateBps: 0,
    labelDe: 'Bildungsleistung steuerfrei (§ 4 Nr. 21 UStG)',
    labelEn: 'VAT-exempt education (§ 4 No. 21 UStG)',
    en16931Category: 'E',
    exemptionReasonCode: 'VATEX-EU-132-1I',
    legalNoticeDe: NOTICE_EDU_DE,
    legalNoticeEn: NOTICE_EDU_EN,
  },
  reverse_charge13b: {
    rule: 'reverse_charge13b',
    rateBps: 0,
    labelDe: 'Reverse Charge (§ 13b UStG)',
    labelEn: 'Reverse charge (§ 13b UStG)',
    en16931Category: 'AE',
    exemptionReasonCode: 'VATEX-EU-AE',
    legalNoticeDe: NOTICE_RC_DE,
    legalNoticeEn: NOTICE_RC_EN,
  },
  small_business19: {
    rule: 'small_business19',
    rateBps: 0,
    labelDe: 'Kleinunternehmer (§ 19 UStG)',
    labelEn: 'Small business (§ 19 UStG)',
    en16931Category: 'E',
    exemptionReasonCode: null,
    legalNoticeDe: NOTICE_SMALL_DE,
    legalNoticeEn: NOTICE_SMALL_EN,
  },
  zero_rated_export: {
    rule: 'zero_rated_export',
    rateBps: 0,
    labelDe: 'Steuerfreie Ausfuhr / Drittland (§ 4 Nr. 1a UStG)',
    labelEn: 'Zero-rated export (§ 4 No. 1a UStG)',
    en16931Category: 'G',
    exemptionReasonCode: 'VATEX-EU-G',
    legalNoticeDe: NOTICE_EXPORT_DE,
    legalNoticeEn: NOTICE_EXPORT_EN,
  },
}

export const TAX_RULE_OPTIONS = (Object.values(TAX_RULES) as TaxRuleMeta[]).map((meta) => ({
  value: meta.rule,
  label: meta.labelDe,
}))

export const BOOKING_CATEGORY_OPTIONS: { value: BookingCategory; label: string }[] = [
  { value: 'customer_invoice', label: 'Kundenrechnung (Erlöse)' },
  { value: 'customer_credit_note', label: 'Kundengutschrift' },
  { value: 'customer_payment', label: 'Zahlungseingang Bank' },
  { value: 'lecturer_invoice', label: 'Dozentenrechnung (Fremdleistung)' },
  { value: 'expense_travel', label: 'Reisekosten Fahrt' },
  { value: 'expense_meals', label: 'Verpflegungsmehraufwand' },
  { value: 'expense_lodging', label: 'Übernachtungskosten' },
  { value: 'expense_general', label: 'Sonstiger Aufwand / Betriebsbedarf' },
  { value: 'bank', label: 'Bankkonto' },
]

export const CHART_OF_ACCOUNTS_OPTIONS: { value: ChartOfAccounts; label: string }[] = [
  { value: 'skr03', label: 'SKR03 (Prozessgliederung)' },
  { value: 'skr04', label: 'SKR04 (Abschlussgliederung)' },
]

export const DUNNING_STAGE_OPTIONS: { value: 'auto' | DunningStage; label: string }[] = [
  { value: 'auto', label: 'Automatisch nach Verzugstagen' },
  { value: 'stage1_reminder', label: 'Stufe 1 · Zahlungserinnerung (0 €)' },
  { value: 'stage2_first_notice', label: 'Stufe 2 · 1. Mahnung (5 €)' },
  { value: 'stage3_final_notice', label: 'Stufe 3 · Letzte Mahnung (15 €)' },
]

export const EINVOICE_UNIT_OPTIONS = [
  { value: 'C62', label: 'Stück / Pauschale (C62)' },
  { value: 'HUR', label: 'Stunde (HUR)' },
  { value: 'DAY', label: 'Tag (DAY)' },
  { value: 'MON', label: 'Monat (MON)' },
]

const DEBTOR_ACCOUNT = '10000'
const CREDITOR_ACCOUNT = '70000'

function inputTaxBuKey(rule: TaxRule): string {
  if (rule === 'standard19') return '9'
  if (rule === 'reduced7') return '8'
  if (rule === 'reverse_charge13b') return '40'
  return ''
}

const SKR03_OUT: Record<TaxRule, [string, string, string]> = {
  standard19: ['8400', '3', 'Erlöse 19 % USt'],
  reduced7: ['8300', '2', 'Erlöse 7 % USt'],
  education_exempt4_21: ['8100', '', 'Steuerfreie Umsätze § 4 Nr. 21 UStG'],
  reverse_charge13b: ['8337', '40', 'Erlöse aus Leistungen § 13b UStG'],
  small_business19: ['8195', '', 'Erlöse als Kleinunternehmer § 19 UStG'],
  zero_rated_export: ['8120', '', 'Steuerfreie Umsätze § 4 Nr. 1a UStG (Export)'],
}

const SKR04_OUT: Record<TaxRule, [string, string, string]> = {
  standard19: ['4400', '3', 'Erlöse 19 % USt'],
  reduced7: ['4300', '2', 'Erlöse 7 % USt'],
  education_exempt4_21: ['4100', '', 'Steuerfreie Umsätze § 4 Nr. 21 UStG'],
  reverse_charge13b: ['4337', '40', 'Erlöse aus Leistungen § 13b UStG'],
  small_business19: ['4185', '', 'Erlöse als Kleinunternehmer § 19 UStG'],
  zero_rated_export: ['4120', '', 'Steuerfreie Umsätze § 4 Nr. 1a UStG (Export)'],
}

const EXPENSE_ACCOUNTS: Record<
  ChartOfAccounts,
  Record<'expense_travel' | 'expense_meals' | 'expense_lodging' | 'expense_general', [string, string]>
> = {
  skr03: {
    expense_travel: ['4660', 'Reisekosten Fahrtkosten'],
    expense_meals: ['4664', 'Reisekosten Verpflegungsmehraufwand'],
    expense_lodging: ['4666', 'Reisekosten Übernachtung'],
    expense_general: ['4980', 'Betriebsbedarf / Sonstiger Aufwand'],
  },
  skr04: {
    expense_travel: ['6650', 'Reisekosten Fahrtkosten'],
    expense_meals: ['6660', 'Reisekosten Verpflegungsmehraufwand'],
    expense_lodging: ['6664', 'Reisekosten Übernachtung'],
    expense_general: ['6800', 'Sonstiger Aufwand / Betriebsbedarf'],
  },
}

const INPUT_TAX_SUFFIX: Record<TaxRule, string> = {
  standard19: '19 % VSt',
  reduced7: '7 % VSt',
  education_exempt4_21: 'steuerfrei',
  reverse_charge13b: '§ 13b UStG',
  small_business19: 'ohne VSt (§ 19 UStG)',
  zero_rated_export: 'Drittland',
}

/** Maps a German chart of accounts, booking category, and tax rule to DATEV accounts and BU key. */
export function accountMapping(
  chart: ChartOfAccounts,
  category: BookingCategory,
  rule: TaxRule,
): AccountMapping {
  const bank = chart === 'skr04' ? '1800' : '1200'
  if (category === 'customer_payment') {
    return { account: bank, contraAccount: DEBTOR_ACCOUNT, buKey: '', label: 'Zahlungseingang Bank' }
  }
  if (category === 'bank') {
    return { account: bank, contraAccount: DEBTOR_ACCOUNT, buKey: '', label: 'Bank' }
  }
  if (category === 'customer_invoice') {
    const [account, buKey, label] = (chart === 'skr04' ? SKR04_OUT : SKR03_OUT)[rule]
    return { account, contraAccount: DEBTOR_ACCOUNT, buKey, label }
  }
  if (category === 'customer_credit_note') {
    if (rule === 'standard19') {
      return {
        account: chart === 'skr04' ? '4736' : '8736',
        contraAccount: DEBTOR_ACCOUNT,
        buKey: '3',
        label: 'Erlösschmälerungen / Gutschriften 19 % USt',
      }
    }
    if (rule === 'reduced7') {
      return {
        account: chart === 'skr04' ? '4731' : '8731',
        contraAccount: DEBTOR_ACCOUNT,
        buKey: '2',
        label: 'Erlösschmälerungen / Gutschriften 7 % USt',
      }
    }
    const [account, buKey, label] = (chart === 'skr04' ? SKR04_OUT : SKR03_OUT)[rule]
    return { account, contraAccount: DEBTOR_ACCOUNT, buKey, label: `Gutschrift ${label}` }
  }
  if (category === 'lecturer_invoice') {
    const account =
      chart === 'skr04'
        ? rule === 'reverse_charge13b'
          ? '5923'
          : '5900'
        : rule === 'reverse_charge13b'
          ? '3123'
          : '3100'
    return {
      account,
      contraAccount: CREDITOR_ACCOUNT,
      buKey: inputTaxBuKey(rule),
      label: `Fremdleistungen Dozenten ${INPUT_TAX_SUFFIX[rule]}`,
    }
  }
  const [account, baseLabel] = EXPENSE_ACCOUNTS[chart][category]
  return {
    account,
    contraAccount: CREDITOR_ACCOUNT,
    buKey: inputTaxBuKey(rule),
    label: `${baseLabel} ${INPUT_TAX_SUFFIX[rule]}`,
  }
}

/** Exact integer-cent VAT breakdown using BigInt half-away-from-zero rounding (mirrors Rust). */
export function computeTaxBreakdownCents(netCents: number, rule: TaxRule): TaxBreakdown {
  const meta = TAX_RULES[rule]
  const net = BigInt(Math.trunc(Number.isFinite(netCents) ? netCents : 0))
  const rate = BigInt(meta.rateBps)
  let vat = 0n
  if (net !== 0n && rate !== 0n) {
    const absNet = net < 0n ? -net : net
    const rounded = (absNet * rate + 5000n) / 10000n
    vat = net < 0n ? -rounded : rounded
  }
  const gross = net + vat
  return {
    netCents: Number(net),
    vatCents: Number(vat),
    grossCents: Number(gross),
    rateBps: meta.rateBps,
    en16931Category: meta.en16931Category,
    exemptionReasonCode: meta.exemptionReasonCode,
    legalNoticeDe: meta.legalNoticeDe,
    legalNoticeEn: meta.legalNoticeEn,
  }
}

/** Computes net cents for one EN 16931 line using exact milli-quantity half-away-from-zero rounding. */
export function computeLineNetCents(unitPriceCents: number, quantityMilli: number): number {
  const price = BigInt(Math.trunc(Number.isFinite(unitPriceCents) ? unitPriceCents : 0))
  const qty = BigInt(Math.max(0, Math.trunc(Number.isFinite(quantityMilli) ? quantityMilli : 0)))
  const absPrice = price < 0n ? -price : price
  const rounded = (absPrice * qty + 500n) / 1000n
  return Number(price < 0n ? -rounded : rounded)
}

function groupThousandsDe(digits: string): string {
  let out = ''
  for (let i = 0; i < digits.length; i++) {
    if (i > 0 && (digits.length - i) % 3 === 0) out += '.'
    out += digits[i]
  }
  return out
}

/** Formats integer minor units with German grouping and comma decimals (e.g. `1.234,56 EUR`). */
export function formatCentsDe(cents: number, currency = 'EUR'): string {
  const safe = Math.trunc(Number.isFinite(cents) ? cents : 0)
  const sign = safe < 0 ? '-' : ''
  const abs = Math.abs(safe)
  const whole = Math.floor(abs / 100)
  const frac = String(abs % 100).padStart(2, '0')
  const suffix = currency.trim() ? ` ${currency.trim().toUpperCase()}` : ''
  return `${sign}${groupThousandsDe(String(whole))},${frac}${suffix}`
}

/** Formats basis points in German percentage style (e.g. `1027` -> `10,27 %`). */
export function formatBpsDe(bps: number): string {
  const safe = Math.trunc(Number.isFinite(bps) ? bps : 0)
  const sign = safe < 0 ? '-' : ''
  const abs = Math.abs(safe)
  return `${sign}${Math.floor(abs / 100)},${String(abs % 100).padStart(2, '0')} %`
}

/** Parses German (`1.234,56`) or dot-decimal (`1234.56`) currency text into exact integer cents. */
export function parseEuroToCents(raw: string): number | null {
  const cleaned = raw.trim().replace(/\s+/g, '')
  if (!cleaned) return null
  const negative = cleaned.startsWith('-')
  const unsigned = negative || cleaned.startsWith('+') ? cleaned.slice(1) : cleaned
  if (!unsigned) return null
  const lastComma = unsigned.lastIndexOf(',')
  const lastDot = unsigned.lastIndexOf('.')
  let normalized = unsigned
  if (lastComma !== -1 && lastDot !== -1) {
    normalized =
      lastComma > lastDot ? unsigned.replaceAll('.', '').replace(',', '.') : unsigned.replaceAll(',', '')
  } else if (lastComma !== -1) {
    normalized = unsigned.replace(',', '.')
  }
  const match = /^(\d+)(?:\.(\d{1,2}))?$/.exec(normalized)
  if (!match) return null
  const whole = BigInt(match[1] ?? '0')
  const frac = (match[2] ?? '').padEnd(2, '0')
  const total = whole * 100n + BigInt(frac)
  const signed = negative ? -total : total
  if (signed > BigInt(Number.MAX_SAFE_INTEGER) || signed < BigInt(Number.MIN_SAFE_INTEGER)) return null
  return Number(signed)
}

/** Validates a trimmed uppercase EU VAT identifier (`^[A-Z]{2}[A-Z0-9]{2,12}$`). */
export function isValidEuVatId(raw: string): boolean {
  return /^[A-Z]{2}[A-Z0-9]{2,12}$/.test(raw.trim())
}

const EU_MEMBER_STATES = new Set([
  'AT',
  'BE',
  'BG',
  'HR',
  'CY',
  'CZ',
  'DK',
  'EE',
  'FI',
  'FR',
  'DE',
  'GR',
  'HU',
  'IE',
  'IT',
  'LV',
  'LT',
  'LU',
  'MT',
  'NL',
  'PL',
  'PT',
  'RO',
  'SK',
  'SI',
  'ES',
  'SE',
])

const ATO_ABN_WEIGHTS = [10, 1, 3, 5, 7, 9, 11, 13, 15, 17, 19] as const

/** Returns true when `countryCode` is one of the 27 EU member states (ISO 3166-1 alpha-2). */
export function isEuMemberState(countryCode: string): boolean {
  return EU_MEMBER_STATES.has(countryCode.trim().toUpperCase())
}

/** Normalizes an Australian Business Number (ABN) to 11 digits and verifies the ATO mod-89 checksum. */
export function normalizeAuAbn(raw: string): string | null {
  let s = raw.trim()
  if (/^abn/i.test(s)) {
    s = s.slice(3).replace(/^[:\s-]+/, '')
  }
  const digits = s.replace(/[ -]+/g, '')
  if (!/^\d{11}$/.test(digits)) return null
  let sum = 0
  for (let i = 0; i < 11; i++) {
    const digit = digits.charCodeAt(i) - 48 - (i === 0 ? 1 : 0)
    sum += digit * (ATO_ABN_WEIGHTS[i] ?? 0)
  }
  return sum % 89 === 0 ? digits : null
}

/** Returns true when `raw` is a valid Australian Business Number (ABN). */
export function isValidAuAbn(raw: string): boolean {
  return normalizeAuAbn(raw) !== null
}

/** Formats a valid Australian Business Number as `XX XXX XXX XXX`. */
export function formatAuAbn(raw: string): string | null {
  const d = normalizeAuAbn(raw)
  if (!d) return null
  return `${d.slice(0, 2)} ${d.slice(2, 5)} ${d.slice(5, 8)} ${d.slice(8, 11)}`
}

/** Returns German and English statutory reverse-charge notices for a seller/buyer country pair. */
export function reverseChargeLegalNotice(
  sellerCountry: string,
  buyerCountry: string,
): { de: string; en: string } {
  const seller = sellerCountry.trim().toUpperCase()
  const buyer = buyerCountry.trim().toUpperCase()
  if (seller === 'AU' && isEuMemberState(buyer)) {
    return { de: NOTICE_RC_AU_EU_DE, en: NOTICE_RC_AU_EU_EN }
  }
  if (!isEuMemberState(seller) && isEuMemberState(buyer)) {
    return { de: NOTICE_RC_THIRD_EU_DE, en: NOTICE_RC_THIRD_EU_EN }
  }
  if (isEuMemberState(seller) && isEuMemberState(buyer) && seller !== buyer) {
    return { de: NOTICE_RC_INTRA_EU_DE, en: NOTICE_RC_INTRA_EU_EN }
  }
  return { de: NOTICE_RC_DE, en: NOTICE_RC_EN }
}

const SEPA_IBAN_LENGTHS: Readonly<Record<string, number>> = {
  AD: 24,
  AL: 28,
  AT: 20,
  BE: 16,
  BG: 22,
  CH: 21,
  CY: 28,
  CZ: 24,
  DE: 22,
  DK: 18,
  EE: 20,
  ES: 24,
  FI: 18,
  FO: 18,
  FR: 27,
  GB: 22,
  GI: 23,
  GL: 18,
  GR: 27,
  HR: 21,
  HU: 28,
  IE: 22,
  IS: 26,
  IT: 27,
  LI: 21,
  LT: 20,
  LU: 20,
  LV: 21,
  MC: 27,
  MD: 24,
  ME: 22,
  MK: 19,
  MT: 31,
  NL: 18,
  NO: 15,
  PL: 28,
  PT: 25,
  RO: 24,
  RS: 22,
  SE: 24,
  SI: 19,
  SK: 24,
  SM: 27,
  VA: 22,
}

/** Validates an IBAN against ISO 13616 SEPA country lengths and streaming mod-97-10 checksum. */
export function validateIbanMod97(raw: string): IbanValidationResult {
  let normalized = ''
  for (const ch of raw) {
    if (ch === ' ') continue
    if (!/[A-Za-z0-9]/.test(ch)) {
      return {
        valid: false,
        normalized: '',
        countryCode: '',
        reason: 'Nur Buchstaben, Ziffern und Leerzeichen erlaubt',
      }
    }
    normalized += ch.toUpperCase()
  }
  const countryCode = normalized.slice(0, 2)
  if (normalized.length < 4) {
    return { valid: false, normalized, countryCode, reason: 'IBAN ist zu kurz' }
  }
  if (!/^[A-Z]{2}$/.test(countryCode)) {
    return { valid: false, normalized, countryCode, reason: 'Ländercode muss aus 2 Buchstaben bestehen' }
  }
  if (!/^\d{2}$/.test(normalized.slice(2, 4))) {
    return { valid: false, normalized, countryCode, reason: 'Prüfziffern müssen numerisch sein' }
  }
  const expectedLen = SEPA_IBAN_LENGTHS[countryCode]
  if (expectedLen === undefined) {
    return { valid: false, normalized, countryCode, reason: 'Ländercode wird für SEPA nicht unterstützt' }
  }
  if (normalized.length !== expectedLen) {
    return {
      valid: false,
      normalized,
      countryCode,
      reason: `Erwartete Länge für ${countryCode}: ${expectedLen} Zeichen`,
    }
  }
  const rearranged = normalized.slice(4) + normalized.slice(0, 4)
  let rem = 0
  for (let i = 0; i < rearranged.length; i++) {
    const code = rearranged.charCodeAt(i)
    if (code >= 48 && code <= 57) {
      rem = (rem * 10 + (code - 48)) % 97
    } else {
      rem = (rem * 100 + (code - 55)) % 97
    }
  }
  if (rem !== 1) {
    return { valid: false, normalized, countryCode, reason: 'Mod-97-Prüfsumme ungültig' }
  }
  return { valid: true, normalized, countryCode }
}

/** Validates and normalizes an 8- or 11-character BIC / SWIFT code. */
export function validateBic(raw: string): BicValidationResult {
  const normalized = raw.replaceAll(' ', '').toUpperCase()
  if (!/^[A-Z0-9]*$/.test(normalized)) {
    return { valid: false, normalized, reason: 'BIC darf nur Buchstaben und Ziffern enthalten' }
  }
  if (normalized.length !== 8 && normalized.length !== 11) {
    return { valid: false, normalized, reason: 'BIC muss 8 oder 11 Zeichen haben' }
  }
  if (!/^[A-Z]{6}/.test(normalized)) {
    return { valid: false, normalized, reason: 'Die ersten 6 Zeichen müssen Buchstaben sein' }
  }
  return { valid: true, normalized }
}

function parseStrictIsoDateUtc(raw: string): number | null {
  const trimmed = raw.trim()
  const match = /^(\d{4})-(\d{2})-(\d{2})$/.exec(trimmed)
  if (!match) return null
  const year = Number(match[1])
  const month = Number(match[2])
  const day = Number(match[3])
  if (year < 1 || month < 1 || month > 12 || day < 1 || day > 31) return null
  const ms = Date.UTC(year, month - 1, day)
  const check = new Date(ms)
  if (check.getUTCFullYear() !== year || check.getUTCMonth() !== month - 1 || check.getUTCDate() !== day) {
    return null
  }
  return ms
}

function formatIsoDateUtc(ms: number): string {
  const dt = new Date(ms)
  const y = String(dt.getUTCFullYear()).padStart(4, '0')
  const m = String(dt.getUTCMonth() + 1).padStart(2, '0')
  const d = String(dt.getUTCDate()).padStart(2, '0')
  return `${y}-${m}-${d}`
}

function stageMetadata(stage: DunningStage): {
  number: 1 | 2 | 3
  labelDe: string
  defaultFeeCents: number
  defaultGraceDays: number
} {
  if (stage === 'stage1_reminder') {
    return { number: 1, labelDe: 'Zahlungserinnerung', defaultFeeCents: 0, defaultGraceDays: 14 }
  }
  if (stage === 'stage2_first_notice') {
    return { number: 2, labelDe: '1. Mahnung', defaultFeeCents: 500, defaultGraceDays: 10 }
  }
  return { number: 3, labelDe: 'Letzte Mahnung', defaultFeeCents: 1500, defaultGraceDays: 7 }
}

/** Previews German § 288 BGB statutory dunning totals using exact Actual/365 integer-cent arithmetic. */
export function evaluateDunningPreview(input: DunningPreviewInput): DunningPreviewResult {
  if (!input.invoiceNumber.trim()) return { ok: false, error: 'Rechnungsnummer fehlt.' }
  if (!input.recipientName.trim()) return { ok: false, error: 'Empfängername fehlt.' }
  if (!/^[A-Z]{3}$/.test(input.currency)) return { ok: false, error: 'Ungültige Währung.' }
  const principalCents = Math.trunc(input.principalCents)
  if (!Number.isFinite(principalCents) || principalCents <= 0) {
    return { ok: false, error: 'Offener Betrag muss größer als 0 sein.' }
  }
  const baseRateBps = input.baseRateBps ?? DEFAULT_BASE_RATE_BPS
  if (baseRateBps < MIN_BASE_RATE_BPS || baseRateBps > MAX_BASE_RATE_BPS) {
    return { ok: false, error: 'Basiszinssatz außerhalb von -5,00 % bis 20,00 %.' }
  }
  const dueMs = parseStrictIsoDateUtc(input.dueDate)
  const asOfMs = parseStrictIsoDateUtc(input.asOfDate)
  if (dueMs === null || asOfMs === null) return { ok: false, error: 'Ungültiges Datum (JJJJ-MM-TT).' }
  const overdueDays = Math.floor((asOfMs - dueMs) / 86_400_000)
  if (overdueDays <= 0) return { ok: false, error: 'Die Rechnung ist am Stichtag nicht überfällig.' }

  const stage: DunningStage =
    input.stageOverride ??
    (overdueDays <= 14
      ? 'stage1_reminder'
      : overdueDays <= 29
        ? 'stage2_first_notice'
        : 'stage3_final_notice')
  const meta = stageMetadata(stage)
  const dunningFeeCents = Math.trunc(input.dunningFeeCents ?? meta.defaultFeeCents)
  if (dunningFeeCents < 0) return { ok: false, error: 'Mahngebühr darf nicht negativ sein.' }

  const marginBps = input.customerType === 'business' ? 900 : 500
  const interestRateBps = baseRateBps + marginBps
  let interestCents = 0
  if (interestRateBps > 0) {
    const denom = 10_000n * 365n
    const num = BigInt(principalCents) * BigInt(interestRateBps) * BigInt(overdueDays)
    interestCents = Number((num + denom / 2n) / denom)
  }
  const b2bFlatFeeCents =
    input.includeB2bFlatFee && input.customerType === 'business' ? B2B_FLAT_FEE_CENTS : 0
  const totalDueCents = principalCents + interestCents + dunningFeeCents + b2bFlatFeeCents
  const graceDays = Math.max(0, Math.trunc(input.paymentGraceDays ?? meta.defaultGraceDays))

  return {
    ok: true,
    assessment: {
      stage,
      stageNumber: meta.number,
      stageLabelDe: meta.labelDe,
      overdueDays,
      newDueDate: formatIsoDateUtc(asOfMs + graceDays * 86_400_000),
      principalCents,
      interestRateBps,
      interestCents,
      dunningFeeCents,
      b2bFlatFeeCents,
      totalDueCents,
    },
  }
}

/** Converts integer minor units between currencies using exact BigInt cross-rate math via EUR. */
export function convertCentsViaSnapshot(
  amountCents: number,
  from: string,
  to: string,
  snapshot: FxRateSnapshot,
): FxConversionResult | null {
  if (!Number.isFinite(amountCents)) return null
  const fromCode = from.trim().toUpperCase()
  const toCode = to.trim().toUpperCase()
  const fromRate = snapshot.rates[fromCode]
  const toRate = snapshot.rates[toCode]
  if (!fromRate || !toRate || fromRate.rate_micros <= 0 || toRate.rate_micros <= 0) return null
  const safeInput = Math.trunc(amountCents)
  let outputCents = safeInput
  if (fromCode !== toCode) {
    const input = BigInt(safeInput)
    const negative = input < 0n
    const absInput = negative ? -input : input
    const denom = BigInt(fromRate.rate_micros)
    const numerator = absInput * BigInt(toRate.rate_micros)
    const quotient = numerator / denom
    const remainder = numerator % denom
    const roundedAbs = remainder >= denom - remainder ? quotient + 1n : quotient
    const signed = negative ? -roundedAbs : roundedAbs
    if (signed > BigInt(Number.MAX_SAFE_INTEGER) || signed < BigInt(Number.MIN_SAFE_INTEGER)) return null
    outputCents = Number(signed)
  }
  return {
    from: fromCode,
    to: toCode,
    inputCents: safeInput,
    outputCents,
    asOf: snapshot.as_of,
    source: snapshot.source,
    fromRateMicros: fromRate.rate_micros,
    toRateMicros: toRate.rate_micros,
  }
}

/** Reads the non-PII SKR03/SKR04 UI preference from localStorage (defaults to `'skr03'`). */
export function readStoredChartOfAccounts(): ChartOfAccounts {
  const raw = readStorage(CHART_OF_ACCOUNTS_STORAGE_KEY)
  return raw === 'skr04' ? 'skr04' : 'skr03'
}

/** Persists the non-PII SKR03/SKR04 UI preference in localStorage. */
export function writeStoredChartOfAccounts(chart: ChartOfAccounts): void {
  writeStorage(CHART_OF_ACCOUNTS_STORAGE_KEY, chart)
}

/** Builds a safe `/functions/v1/portal-api/v1/<path>` URL matching `document-download.ts` checks. */
export function portalApiUrl(baseUrl: string, path: string): URL {
  const endpoint = new URL(baseUrl)
  const local = ['localhost', '127.0.0.1', '[::1]'].includes(endpoint.hostname)
  if (
    endpoint.username ||
    endpoint.password ||
    endpoint.search ||
    endpoint.hash ||
    (endpoint.protocol !== 'https:' && !(local && endpoint.protocol === 'http:'))
  ) {
    throw new Error('PORTAL_API_ENDPOINT_INVALID')
  }
  const cleanPath = path.replace(/^\/+/, '')
  endpoint.pathname = `${endpoint.pathname.replace(/\/+$/, '')}/functions/v1/portal-api/v1/${cleanPath}`
  return endpoint
}

function buildHeaders(opts: {
  accessToken?: string
  apikey?: string
  json?: boolean
}): Record<string, string> {
  const headers: Record<string, string> = {}
  if (opts.accessToken) headers.Authorization = `Bearer ${opts.accessToken}`
  if (opts.apikey) headers.apikey = opts.apikey
  if (opts.json) headers['Content-Type'] = 'application/json'
  return headers
}

async function extractApiErrorMessage(res: Response, fallback: string): Promise<string> {
  let reqId = recordErrorRequestId(res.headers.get('x-request-id'))
  let message = fallback
  try {
    const contentType = res.headers.get('content-type') ?? ''
    if (contentType.includes('json')) {
      const body = (await res.json()) as {
        detail?: unknown
        title?: unknown
        message?: unknown
        request_id?: unknown
      }
      if (body.request_id !== undefined) {
        reqId = recordErrorRequestId(body.request_id) ?? reqId
      }
      if (typeof body.detail === 'string' && body.detail.trim()) message = body.detail
      else if (typeof body.message === 'string' && body.message.trim()) message = body.message
      else if (typeof body.title === 'string' && body.title.trim()) message = body.title
    } else {
      const text = (await res.text()).trim()
      if (text && text.length <= 240) message = text
    }
  } catch {
    // Ignore malformed error body and fall through to generic message.
  }
  return formatErrorWithRequestId(message, reqId)
}

function safeFileSegment(value: string, fallback: string): string {
  const cleaned = value
    .trim()
    .replace(/[^A-Za-z0-9._-]+/g, '-')
    .replace(/^-+|-+$/g, '')
  return cleaned || fallback
}

/** Fetches the latest EUR-based ECB foreign-exchange reference rate snapshot. */
export async function fetchEcbFxRates(opts: {
  baseUrl: string
  accessToken: string
  apikey?: string
  signal?: AbortSignal
}): Promise<FxRateSnapshot> {
  const res = await fetch(portalApiUrl(opts.baseUrl, 'ecb_fx_rates'), {
    method: 'GET',
    cache: 'no-store',
    credentials: 'omit',
    redirect: 'error',
    signal: opts.signal,
    headers: buildHeaders({ accessToken: opts.accessToken, apikey: opts.apikey }),
  })
  if (!res.ok) throw new Error(await extractApiErrorMessage(res, 'EZB-Kurse konnten nicht geladen werden.'))
  return (await res.json()) as FxRateSnapshot
}

/** Generates and downloads an XRechnung 3.0 XML or ZUGFeRD 2.x hybrid PDF invoice. */
export async function downloadEinvoiceDocument(opts: {
  baseUrl: string
  accessToken: string
  apikey?: string
  payload: EinvoiceRequestPayload
  filename?: string
  signal?: AbortSignal
}): Promise<void> {
  const res = await fetch(portalApiUrl(opts.baseUrl, 'invoice_e_document'), {
    method: 'POST',
    cache: 'no-store',
    credentials: 'omit',
    redirect: 'error',
    signal: opts.signal,
    headers: buildHeaders({ accessToken: opts.accessToken, apikey: opts.apikey, json: true }),
    body: JSON.stringify(opts.payload),
  })
  if (!res.ok) throw new Error(await extractApiErrorMessage(res, 'E-Rechnung konnte nicht erstellt werden.'))
  const blob = await res.blob()
  const isXml =
    opts.payload.format === 'xrechnung' ||
    (res.headers.get('content-type') ?? '').toLowerCase().includes('xml')
  const ext = isXml ? 'xml' : 'pdf'
  const fallbackName = `${safeFileSegment(opts.payload.invoice.invoice_number, 'rechnung')}-${opts.payload.format}.${ext}`
  saveBlob(blob, opts.filename ?? fallbackName)
}

/** Validates and downloads an ISO 20022 SEPA `pain.001.001.09` credit transfer batch XML. */
export async function downloadSepaBatchXml(opts: {
  baseUrl: string
  accessToken: string
  apikey?: string
  batch: SepaPayoutBatchPayload
  filename?: string
  signal?: AbortSignal
}): Promise<void> {
  const res = await fetch(portalApiUrl(opts.baseUrl, 'sepa_payout_xml'), {
    method: 'POST',
    cache: 'no-store',
    credentials: 'omit',
    redirect: 'error',
    signal: opts.signal,
    headers: buildHeaders({ accessToken: opts.accessToken, apikey: opts.apikey, json: true }),
    body: JSON.stringify(opts.batch),
  })
  if (!res.ok) {
    throw new Error(await extractApiErrorMessage(res, 'SEPA-XML konnte nicht erstellt werden.'))
  }
  const blob = await res.blob()
  saveBlob(blob, opts.filename ?? `sepa-${safeFileSegment(opts.batch.message_id, 'batch')}.xml`)
}

/** Generates and downloads a German statutory dunning notice (*Mahnung*) PDF. */
export async function downloadDunningNoticePdf(opts: {
  baseUrl: string
  accessToken: string
  apikey?: string
  payload: DunningRequestPayload
  filename?: string
  signal?: AbortSignal
}): Promise<void> {
  const res = await fetch(portalApiUrl(opts.baseUrl, 'dunning_notice_pdf'), {
    method: 'POST',
    cache: 'no-store',
    credentials: 'omit',
    redirect: 'error',
    signal: opts.signal,
    headers: buildHeaders({ accessToken: opts.accessToken, apikey: opts.apikey, json: true }),
    body: JSON.stringify(opts.payload),
  })
  if (!res.ok) {
    throw new Error(await extractApiErrorMessage(res, 'Mahnung konnte nicht erstellt werden.'))
  }
  const blob = await res.blob()
  saveBlob(
    blob,
    opts.filename ?? `mahnung-${safeFileSegment(opts.payload.dunning.invoice_number, 'entwurf')}.pdf`,
  )
}

/** Generates and downloads a signed certificate PDF and returns its `X-Certificate-Verify-Token`. */
export async function downloadVerifiedCertificatePdf(opts: {
  baseUrl: string
  accessToken: string
  apikey?: string
  payload: CertificatePdfPayload
  filename?: string
  signal?: AbortSignal
}): Promise<{ verifyToken: string | null }> {
  const res = await fetch(portalApiUrl(opts.baseUrl, 'certificate_pdf'), {
    method: 'POST',
    cache: 'no-store',
    credentials: 'omit',
    redirect: 'error',
    signal: opts.signal,
    headers: buildHeaders({ accessToken: opts.accessToken, apikey: opts.apikey, json: true }),
    body: JSON.stringify(opts.payload),
  })
  if (!res.ok) {
    throw new Error(await extractApiErrorMessage(res, 'Zertifikat-PDF konnte nicht erstellt werden.'))
  }
  const verifyToken = res.headers.get('X-Certificate-Verify-Token')
  const blob = await res.blob()
  saveBlob(
    blob,
    opts.filename ?? `zertifikat-${safeFileSegment(opts.payload.certificate_id, 'nachweis')}.pdf`,
  )
  return { verifyToken }
}

/** Publicly verifies a signed Luminovia certificate token without requiring a user session. */
export async function verifyCertificateToken(opts: {
  baseUrl: string
  token: string
  apikey?: string
  signal?: AbortSignal
}): Promise<{ ok: true; data: CertificateVerifyResult } | { ok: false; status: number; message: string }> {
  const trimmed = opts.token.trim()
  if (!trimmed) {
    return { ok: false, status: 400, message: 'Bitte gib einen Prüfcode ein.' }
  }
  const url = portalApiUrl(opts.baseUrl, 'certificate_verify')
  url.searchParams.set('token', trimmed)
  const res = await fetch(url, {
    method: 'GET',
    cache: 'no-store',
    credentials: 'omit',
    redirect: 'error',
    signal: opts.signal,
    headers: buildHeaders({ apikey: opts.apikey }),
  })
  if (!res.ok) {
    const fallback =
      res.status === 404
        ? 'Dieser Prüfcode ist ungültig oder die Signatur stimmt nicht überein.'
        : 'Die Zertifikatsprüfung ist derzeit nicht erreichbar.'
    return { ok: false, status: res.status, message: await extractApiErrorMessage(res, fallback) }
  }
  return { ok: true, data: (await res.json()) as CertificateVerifyResult }
}

/** Returns a local YYYY-MM-DD date string shifted by `offsetDays` from today. */
export function isoTodayOffset(offsetDays = 0): string {
  const now = new Date()
  const utc = Date.UTC(now.getUTCFullYear(), now.getUTCMonth(), now.getUTCDate() + offsetDays)
  return formatIsoDateUtc(utc)
}

/** Formats integer cents as a plain dot-free German edit string (e.g. `123456` -> `1234,56`). */
export function centsToEditValue(cents: number): string {
  const safe = Math.trunc(Number.isFinite(cents) ? cents : 0)
  const sign = safe < 0 ? '-' : ''
  const abs = Math.abs(safe)
  return `${sign}${Math.floor(abs / 100)},${String(abs % 100).padStart(2, '0')}`
}

/** Parses a decimal quantity string into integer milli-units (`1,5` -> `1500`). */
export function parseQtyToMilli(raw: string): number {
  const cleaned = raw.trim().replace(',', '.')
  const match = /^(\d+)(?:\.(\d{1,3}))?$/.exec(cleaned)
  if (!match) return 0
  return Number(match[1]) * 1000 + Number((match[2] ?? '').padEnd(3, '0'))
}

/** Converts optional trimmed form text to `null` for strict Rust `Option<String>` payloads. */
export function trimOrNull(raw: string): string | null {
  const trimmed = raw.trim()
  return trimmed ? trimmed : null
}

/** Builds a clean `EinvoiceRequestPayload` from editable form state and throws on invalid line math. */
export function computeEinvoiceTotals(
  lines: readonly { unitPrice: string; qty: string; taxRule: TaxRule }[],
  sellerCountry = 'DE',
  buyerCountry = 'DE',
): { netCents: number; vatCents: number; grossCents: number; notices: string[] } {
  const groupBases = new Map<TaxRule, number>()
  let netCents = 0
  for (const line of lines) {
    const unitCents = parseEuroToCents(line.unitPrice) ?? 0
    const qtyMilli = parseQtyToMilli(line.qty)
    const lineNet = computeLineNetCents(unitCents, qtyMilli)
    netCents += lineNet
    groupBases.set(line.taxRule, (groupBases.get(line.taxRule) ?? 0) + lineNet)
  }
  let vatCents = 0
  const notices: string[] = []
  for (const [rule, basis] of groupBases.entries()) {
    const bd = computeTaxBreakdownCents(basis, rule)
    vatCents += bd.vatCents
    const notice =
      rule === 'reverse_charge13b'
        ? reverseChargeLegalNotice(sellerCountry, buyerCountry).de
        : bd.legalNoticeDe
    if (notice && !notices.includes(notice)) notices.push(notice)
  }
  return { netCents, vatCents, grossCents: netCents + vatCents, notices }
}

export interface EinvoiceLineDraft {
  id: string
  description: string
  qty: string
  unitCode: string
  unitPrice: string
  taxRule: TaxRule
}

export interface EinvoiceDraft {
  format: 'xrechnung' | 'zugferd'
  typeCode: '380' | '381'
  number: string
  buyerRef: string
  issueDate: string
  dueDate: string
  currency: string
  sellerName: string
  sellerStreet: string
  sellerZip: string
  sellerCity: string
  sellerCountry: string
  sellerVatId: string
  sellerTaxNo: string
  sellerIban: string
  sellerBic: string
  sellerContactName: string
  sellerContactPhone: string
  sellerEmail: string
  buyerName: string
  buyerStreet: string
  buyerZip: string
  buyerCity: string
  buyerCountry: string
  buyerVatId: string
  buyerEmail: string
}

export interface SepaTransferDraft {
  endToEndId: string
  creditorName: string
  creditorIban: string
  creditorBic: string
  amount: string
  remittanceInfo: string
}

export interface SepaBatchDraft {
  messageId: string
  execDate: string
  debtorName: string
  debtorIban: string
  debtorBic: string
  batchBooking: boolean
}

export interface DunningDraft {
  number: string
  recipient: string
  currency: string
  amount: string
  dueDate: string
  asOfDate: string
  customerType: DunningCustomerType
  stage: 'auto' | DunningStage
  baseRateBps: string
  fee: string
  b2bFlatFee: boolean
}

export const EINVOICE_FORMAT_OPTIONS = [
  { value: 'xrechnung', label: 'XRechnung 3.0 (XML)' },
  { value: 'zugferd', label: 'ZUGFeRD 2.x (Hybrid-PDF)' },
]
export const EINVOICE_TYPE_OPTIONS = [
  { value: '380', label: 'Rechnung (380)' },
  { value: '381', label: 'Gutschrift (381)' },
]
export const DUNNING_CUSTOMER_OPTIONS = [
  { value: 'business', label: 'Geschäftskunde (B2B · +9 %)' },
  { value: 'consumer', label: 'Verbraucher (B2C · +5 %)' },
]

export function createEinvoiceDraft(): EinvoiceDraft {
  return {
    format: 'xrechnung',
    typeCode: '380',
    number: 'RE-2026-001',
    buyerRef: '',
    issueDate: isoTodayOffset(0),
    dueDate: isoTodayOffset(14),
    currency: 'EUR',
    sellerName: 'Luminovia Training & Consulting',
    sellerStreet: '',
    sellerZip: '',
    sellerCity: '',
    sellerCountry: 'DE',
    sellerVatId: '',
    sellerTaxNo: '',
    sellerIban: '',
    sellerBic: '',
    sellerContactName: '',
    sellerContactPhone: '',
    sellerEmail: '',
    buyerName: '',
    buyerStreet: '',
    buyerZip: '',
    buyerCity: '',
    buyerCountry: 'DE',
    buyerVatId: '',
    buyerEmail: '',
  }
}

export function createSepaBatchDraft(): SepaBatchDraft {
  return {
    messageId: `LUM-${isoTodayOffset(0).replaceAll('-', '')}-001`,
    execDate: isoTodayOffset(1),
    debtorName: 'Luminovia Training & Consulting GmbH',
    debtorIban: '',
    debtorBic: '',
    batchBooking: true,
  }
}

export function createDunningDraft(): DunningDraft {
  return {
    number: 'RE-2026-001',
    recipient: '',
    currency: 'EUR',
    amount: '0,00',
    dueDate: isoTodayOffset(-20),
    asOfDate: isoTodayOffset(0),
    customerType: 'business',
    stage: 'auto',
    baseRateBps: String(DEFAULT_BASE_RATE_BPS),
    fee: '',
    b2bFlatFee: true,
  }
}

export function buildEinvoicePayload(
  draft: EinvoiceDraft,
  lines: readonly EinvoiceLineDraft[],
): EinvoiceRequestPayload {
  return {
    format: draft.format,
    invoice: {
      invoice_number: draft.number.trim(),
      type_code: draft.typeCode,
      issue_date: draft.issueDate.trim(),
      due_date: draft.dueDate.trim(),
      currency: draft.currency.trim().toUpperCase(),
      buyer_reference: trimOrNull(draft.buyerRef),
      seller: {
        name: draft.sellerName.trim(),
        street: draft.sellerStreet.trim(),
        postal_code: draft.sellerZip.trim(),
        city: draft.sellerCity.trim(),
        country_code: draft.sellerCountry.trim().toUpperCase(),
        vat_id: trimOrNull(draft.sellerVatId),
        tax_number: trimOrNull(draft.sellerTaxNo),
        iban: trimOrNull(draft.sellerIban),
        bic: trimOrNull(draft.sellerBic),
        email: trimOrNull(draft.sellerEmail),
        contact_name: trimOrNull(draft.sellerContactName),
        contact_phone: trimOrNull(draft.sellerContactPhone),
        contact_email: trimOrNull(draft.sellerEmail),
      },
      buyer: {
        name: draft.buyerName.trim(),
        street: draft.buyerStreet.trim(),
        postal_code: draft.buyerZip.trim(),
        city: draft.buyerCity.trim(),
        country_code: draft.buyerCountry.trim().toUpperCase(),
        vat_id: trimOrNull(draft.buyerVatId),
        email: trimOrNull(draft.buyerEmail),
      },
      lines: lines.map((line) => ({
        id: line.id.trim(),
        description: line.description.trim(),
        quantity_milli: parseQtyToMilli(line.qty),
        unit_code: line.unitCode,
        unit_price_cents: parseEuroToCents(line.unitPrice) ?? 0,
        tax_rule: line.taxRule,
      })),
    },
  }
}

export function buildSepaPayload(
  draft: SepaBatchDraft,
  transfers: readonly SepaTransferDraft[],
): SepaPayoutBatchPayload {
  return {
    message_id: draft.messageId.trim(),
    creation_date_time: `${isoTodayOffset(0)}T12:00:00Z`,
    requested_execution_date: draft.execDate.trim(),
    debtor_name: draft.debtorName.trim(),
    debtor_iban: draft.debtorIban.trim(),
    debtor_bic: trimOrNull(draft.debtorBic),
    batch_booking: draft.batchBooking,
    transfers: transfers.map((tx) => ({
      end_to_end_id: tx.endToEndId.trim(),
      creditor_name: tx.creditorName.trim(),
      creditor_iban: tx.creditorIban.trim(),
      creditor_bic: trimOrNull(tx.creditorBic),
      amount_cents: parseEuroToCents(tx.amount) ?? 0,
      remittance_info: tx.remittanceInfo.trim(),
    })),
  }
}

export function buildDunningPayload(draft: DunningDraft): DunningRequestPayload {
  const parsedRate = Number(draft.baseRateBps)
  return {
    dunning: {
      invoice_number: draft.number.trim(),
      recipient_name: draft.recipient.trim(),
      currency: draft.currency.trim().toUpperCase(),
      principal_cents: parseEuroToCents(draft.amount) ?? 0,
      due_date: draft.dueDate.trim(),
      as_of_date: draft.asOfDate.trim(),
      customer_type: draft.customerType,
      stage_override: draft.stage === 'auto' ? null : draft.stage,
      base_rate_bps: Number.isFinite(parsedRate) ? parsedRate : DEFAULT_BASE_RATE_BPS,
      dunning_fee_cents: draft.fee.trim() ? (parseEuroToCents(draft.fee) ?? 0) : null,
      include_b2b_flat_fee: draft.b2bFlatFee,
    },
  }
}

export function previewDunningDraft(draft: DunningDraft): DunningPreviewResult {
  const parsedRate = Number(draft.baseRateBps)
  return evaluateDunningPreview({
    invoiceNumber: draft.number,
    recipientName: draft.recipient,
    currency: draft.currency.trim().toUpperCase(),
    principalCents: parseEuroToCents(draft.amount) ?? 0,
    dueDate: draft.dueDate,
    asOfDate: draft.asOfDate,
    customerType: draft.customerType,
    stageOverride: draft.stage === 'auto' ? null : draft.stage,
    baseRateBps: Number.isFinite(parsedRate) ? parsedRate : DEFAULT_BASE_RATE_BPS,
    dunningFeeCents: draft.fee.trim() ? (parseEuroToCents(draft.fee) ?? -1) : null,
    includeB2bFlatFee: draft.b2bFlatFee,
  })
}

export function applyInvoiceSeedToDrafts(
  ei: EinvoiceDraft,
  dun: DunningDraft,
  seed: FinanceEngineInvoiceSeed,
): { eiLines: EinvoiceLineDraft[]; sepaTxs: SepaTransferDraft[] } {
  const amt = centsToEditValue(seed.amountCents)
  ei.number = seed.number
  dun.number = seed.number
  ei.currency = seed.currency
  dun.currency = seed.currency
  ei.buyerName = seed.recipientName
  dun.recipient = seed.recipientName
  ei.issueDate = /^\d{4}-\d{2}-\d{2}$/.test(seed.issuedOn) ? seed.issuedOn : isoTodayOffset(0)
  ei.dueDate = /^\d{4}-\d{2}-\d{2}$/.test(seed.dueOn) ? seed.dueOn : isoTodayOffset(14)
  if (/^\d{4}-\d{2}-\d{2}$/.test(seed.dueOn)) dun.dueDate = seed.dueOn
  dun.amount = amt
  return {
    eiLines: [
      {
        id: '1',
        description: `Leistung ${seed.number}`,
        qty: '1',
        unitCode: 'C62',
        unitPrice: amt,
        taxRule: 'standard19',
      },
    ],
    sepaTxs: [
      {
        endToEndId: seed.number.slice(0, 35) || 'PAY-001',
        creditorName: seed.recipientName,
        creditorIban: seed.iban ?? '',
        creditorBic: seed.bic ?? '',
        amount: amt,
        remittanceInfo: `Rechnung ${seed.number}`,
      },
    ],
  }
}

export function financeInvoicesToSeeds(
  list: readonly {
    number: string
    user_name: string
    currency: string
    total_amount: number
    paid_amount: number
    issued_on: string
    due_on: string
  }[],
): FinanceEngineInvoiceSeed[] {
  return list.map((inv) => {
    const open = Math.max(0, inv.total_amount - inv.paid_amount)
    return {
      number: inv.number,
      recipientName: inv.user_name,
      currency: inv.currency,
      amountCents: parseEuroToCents(open.toFixed(2)) || parseEuroToCents(inv.total_amount.toFixed(2)) || 0,
      issuedOn: inv.issued_on,
      dueOn: inv.due_on,
    }
  })
}

export function skr04DatevRows(
  list: readonly {
    number: string
    user_name: string
    currency: string
    total_amount: number
    status: string
    issued_on: string
  }[],
  outgoing: boolean,
) {
  return list.map((inv) => ({
    amount: inv.total_amount.toFixed(2),
    debitCredit: (inv.status === 'cancelled' ? 'H' : 'S') as 'S' | 'H',
    currency: inv.currency,
    documentDate: inv.issued_on,
    reference: inv.number,
    bookingText: `${inv.number} ${inv.user_name}`.trim(),
    account: outgoing ? '10000' : '5900',
    contraAccount: outgoing ? '4400' : '70000',
    bookingCategory: (outgoing ? 'revenue' : 'expense') as 'revenue' | 'expense',
    taxRule: 'standard19' as TaxRule,
  }))
}

export interface EngineFieldDef<K extends string> {
  key: K
  label?: string
  placeholder?: string
  type?: 'text' | 'date'
  maxlength?: number
  span?: string
  items?: { value: string; label: string }[]
}

export const EINVOICE_META_FIELDS: readonly EngineFieldDef<
  'format' | 'typeCode' | 'number' | 'currency' | 'buyerRef' | 'issueDate' | 'dueDate'
>[] = [
  { key: 'format', label: 'Format', items: EINVOICE_FORMAT_OPTIONS },
  { key: 'typeCode', label: 'Belegart', items: EINVOICE_TYPE_OPTIONS },
  { key: 'number', label: 'Rechnungsnr.' },
  { key: 'currency', label: 'Währung', maxlength: 3 },
  { key: 'buyerRef', label: 'Leitweg-ID', placeholder: '04011000-12345-67' },
  { key: 'issueDate', label: 'Ausgestellt am', type: 'date' },
  { key: 'dueDate', label: 'Fällig am', type: 'date' },
]

export const EINVOICE_SELLER_FIELDS: readonly EngineFieldDef<
  | 'sellerName'
  | 'sellerStreet'
  | 'sellerCountry'
  | 'sellerZip'
  | 'sellerCity'
  | 'sellerVatId'
  | 'sellerTaxNo'
  | 'sellerIban'
  | 'sellerBic'
  | 'sellerContactName'
  | 'sellerContactPhone'
  | 'sellerEmail'
>[] = [
  { key: 'sellerName', placeholder: 'Firmenname', span: 'col-span-3' },
  { key: 'sellerStreet', placeholder: 'Straße', span: 'col-span-2' },
  { key: 'sellerCountry', placeholder: 'DE / AU', maxlength: 2 },
  { key: 'sellerZip', placeholder: 'PLZ' },
  { key: 'sellerCity', placeholder: 'Ort', span: 'col-span-2' },
  { key: 'sellerVatId', placeholder: 'USt-IdNr. (opt. bei Drittland/ABN)', span: 'col-span-2' },
  { key: 'sellerTaxNo', placeholder: 'Steuernr. / AU ABN' },
  { key: 'sellerIban', placeholder: 'IBAN', span: 'col-span-2' },
  { key: 'sellerBic', placeholder: 'BIC' },
  { key: 'sellerContactName', placeholder: 'Ansprechpartner (BR-DE-2)', span: 'col-span-2' },
  { key: 'sellerContactPhone', placeholder: 'Telefon (BR-DE-6)' },
  { key: 'sellerEmail', placeholder: 'E-Mail Verkäufer (BR-DE-7 / R010)', span: 'col-span-3' },
]

export const EINVOICE_BUYER_FIELDS: readonly EngineFieldDef<
  'buyerName' | 'buyerStreet' | 'buyerCountry' | 'buyerZip' | 'buyerCity' | 'buyerVatId' | 'buyerEmail'
>[] = [
  { key: 'buyerName', placeholder: 'Name / Organisation', span: 'col-span-3' },
  { key: 'buyerStreet', placeholder: 'Straße', span: 'col-span-2' },
  { key: 'buyerCountry', placeholder: 'DE', maxlength: 2 },
  { key: 'buyerZip', placeholder: 'PLZ' },
  { key: 'buyerCity', placeholder: 'Ort', span: 'col-span-2' },
  { key: 'buyerVatId', placeholder: 'USt-IdNr. Kunde (Pflicht § 13b)', span: 'col-span-3' },
  { key: 'buyerEmail', placeholder: 'E-Mail Empfänger (PEPPOL R020)', span: 'col-span-3' },
]

export const DUNNING_FIELDS: readonly EngineFieldDef<
  | 'number'
  | 'recipient'
  | 'amount'
  | 'dueDate'
  | 'asOfDate'
  | 'customerType'
  | 'stage'
  | 'baseRateBps'
  | 'fee'
>[] = [
  { key: 'number', label: 'Rechnungsnr.' },
  { key: 'recipient', label: 'Empfänger' },
  { key: 'amount', label: 'Offener Betrag', placeholder: '1000,00' },
  { key: 'dueDate', label: 'Fällig am', type: 'date' },
  { key: 'asOfDate', label: 'Stichtag', type: 'date' },
  { key: 'customerType', label: 'Kundentyp', items: DUNNING_CUSTOMER_OPTIONS },
  { key: 'stage', label: 'Mahnstufe', items: DUNNING_STAGE_OPTIONS },
  { key: 'baseRateBps', label: 'Basiszinssatz (bps)', placeholder: '127' },
  { key: 'fee', label: 'Mahngebühr opt.', placeholder: 'Auto' },
]

export const ENGINE_DIALOG_TABS = [
  { value: 'einvoice', slot: 'einvoice', label: 'E-Rechnung', icon: 'i-lucide-file-code-2' },
  { value: 'sepa', slot: 'sepa', label: 'SEPA pain.001', icon: 'i-lucide-landmark' },
  { value: 'dunning', slot: 'dunning', label: 'Mahnwesen', icon: 'i-lucide-bell-ring' },
  { value: 'accounting', slot: 'accounting', label: 'SKR03/04 & FX', icon: 'i-lucide-calculator' },
]

export function dunningSummaryRows(a: DunningAssessmentPreview, currency: string) {
  const rows = [
    { label: 'Hauptforderung', value: formatCentsDe(a.principalCents, currency), strong: false },
    {
      label: `Verzugszinsen (${formatBpsDe(a.interestRateBps)} p. a.)`,
      value: formatCentsDe(a.interestCents, currency),
      strong: false,
    },
    { label: 'Mahngebühr', value: formatCentsDe(a.dunningFeeCents, currency), strong: false },
  ]
  if (a.b2bFlatFeeCents > 0) {
    rows.push({
      label: 'Kostenpauschale B2B (§ 288 Abs. 5 BGB)',
      value: formatCentsDe(a.b2bFlatFeeCents, currency),
      strong: false,
    })
  }
  rows.push({
    label: `Gesamtbetrag (neu: ${a.newDueDate})`,
    value: formatCentsDe(a.totalDueCents, currency),
    strong: true,
  })
  return rows
}

export function createEmptyLine(index: number): EinvoiceLineDraft {
  return {
    id: String(index),
    description: '',
    qty: '1',
    unitCode: 'C62',
    unitPrice: '0,00',
    taxRule: 'standard19',
  }
}

export function createEmptyTransfer(index: number): SepaTransferDraft {
  return {
    endToEndId: `PAY-${String(index).padStart(3, '0')}`,
    creditorName: '',
    creditorIban: '',
    creditorBic: '',
    amount: '0,00',
    remittanceInfo: '',
  }
}

export const EINVOICE_LINE_FIELDS: readonly EngineFieldDef<
  'description' | 'qty' | 'unitCode' | 'unitPrice' | 'taxRule'
>[] = [
  { key: 'description', placeholder: 'Beschreibung', span: 'sm:col-span-4' },
  { key: 'qty', placeholder: 'Menge', span: 'sm:col-span-1' },
  { key: 'unitCode', items: EINVOICE_UNIT_OPTIONS, span: 'sm:col-span-2' },
  { key: 'unitPrice', placeholder: 'Netto', span: 'sm:col-span-2' },
  { key: 'taxRule', items: TAX_RULE_OPTIONS, span: 'sm:col-span-2' },
]

export const SEPA_BATCH_FIELDS: readonly EngineFieldDef<'messageId' | 'execDate' | 'debtorName'>[] = [
  { key: 'messageId', label: 'Nachrichten-ID' },
  { key: 'execDate', label: 'Ausführung', type: 'date' },
  { key: 'debtorName', label: 'Auftraggeber' },
]

export const SEPA_TX_FIELDS: readonly EngineFieldDef<
  'endToEndId' | 'creditorName' | 'creditorIban' | 'amount' | 'creditorBic' | 'remittanceInfo'
>[] = [
  { key: 'endToEndId', placeholder: 'End-to-End-ID', span: 'sm:col-span-2' },
  { key: 'creditorName', placeholder: 'Empfänger', span: 'sm:col-span-3' },
  { key: 'creditorIban', placeholder: 'IBAN', span: 'sm:col-span-3' },
  { key: 'amount', placeholder: 'EUR', span: 'sm:col-span-2' },
  { key: 'creditorBic', placeholder: 'BIC opt.', span: 'sm:col-span-2' },
  { key: 'remittanceInfo', placeholder: 'Verwendungszweck (max. 140)', span: 'sm:col-span-10' },
]

export function createFinanceEngineDialogModel(opts: {
  initialTab: FinanceEngineTab
  getAuth: () => { baseUrl: string; accessToken: string; apikey?: string; signal: AbortSignal }
  getInvoices: () => readonly FinanceEngineInvoiceSeed[]
}) {
  const activeTab = ref<FinanceEngineTab>(opts.initialTab)
  const busy = ref(false)
  const errorText = ref('')
  const statusText = ref('')
  const selectedSeed = ref('')
  const ei = reactive(createEinvoiceDraft())
  const eiLines = shallowRef<EinvoiceLineDraft[]>([createEmptyLine(1)])
  const sepa = reactive(createSepaBatchDraft())
  const sepaTxs = shallowRef<SepaTransferDraft[]>([createEmptyTransfer(1)])
  const dun = reactive(createDunningDraft())
  const chart = ref<ChartOfAccounts>(readStoredChartOfAccounts())
  const mapCategory = ref<BookingCategory>('customer_invoice')
  const mapTaxRule = ref<TaxRule>('standard19')
  const fxSnapshot = shallowRef<FxRateSnapshot | null>(null)
  const fxLoading = ref(false)
  const fxAmount = ref('1000,00')
  const fxFrom = ref('EUR')
  const fxTo = ref('USD')

  const seedItems = computed(() =>
    opts.getInvoices().map((i) => ({ value: i.number, label: `${i.number} · ${i.recipientName}` })),
  )
  const sellerIban = computed(() => (ei.sellerIban.trim() ? validateIbanMod97(ei.sellerIban) : null))
  const debtorIban = computed(() => (sepa.debtorIban.trim() ? validateIbanMod97(sepa.debtorIban) : null))
  const debtorBic = computed(() => (sepa.debtorBic.trim() ? validateBic(sepa.debtorBic) : null))
  const eiTotals = computed(() => computeEinvoiceTotals(eiLines.value, ei.sellerCountry, ei.buyerCountry))
  const sepaSum = computed(() =>
    sepaTxs.value.reduce((s, t) => s + Math.max(0, parseEuroToCents(t.amount) ?? 0), 0),
  )
  const dunPreview = computed(() => previewDunningDraft(dun))
  const dunRows = computed(() =>
    dunPreview.value.ok ? dunningSummaryRows(dunPreview.value.assessment, dun.currency) : [],
  )
  const currentMap = computed(() => accountMapping(chart.value, mapCategory.value, mapTaxRule.value))
  const fxItems = computed(() =>
    Object.keys(fxSnapshot.value?.rates ?? { EUR: 1, USD: 1, CHF: 1, GBP: 1, AUD: 1 })
      .sort()
      .map((c) => ({ value: c, label: c })),
  )
  const fxResult = computed(() => {
    const c = parseEuroToCents(fxAmount.value)
    return c !== null && fxSnapshot.value
      ? convertCentsViaSnapshot(c, fxFrom.value, fxTo.value, fxSnapshot.value)
      : null
  })
  const applySeed = (seed?: FinanceEngineInvoiceSeed | null) => {
    if (!seed) return
    selectedSeed.value = seed.number
    const next = applyInvoiceSeedToDrafts(ei, dun, seed)
    eiLines.value = next.eiLines
    sepaTxs.value = next.sepaTxs
  }
  const patchTx = (idx: number, key: keyof SepaTransferDraft, val: string) => {
    sepaTxs.value = sepaTxs.value.map((t, i) => (i === idx ? { ...t, [key]: val } : t))
  }
  const run = async (fn: () => Promise<void>, okMsg: string) => {
    if (busy.value) return
    busy.value = true
    errorText.value = statusText.value = ''
    try {
      await fn()
      statusText.value = okMsg
    } catch (err) {
      errorText.value = err instanceof Error ? err.message : 'Aktion fehlgeschlagen.'
    } finally {
      busy.value = false
    }
  }
  const loadFx = async () => {
    if (fxLoading.value) return
    fxLoading.value = true
    errorText.value = ''
    try {
      fxSnapshot.value = await fetchEcbFxRates(opts.getAuth())
    } catch (err) {
      errorText.value = err instanceof Error ? err.message : 'EZB-Kurse nicht verfügbar.'
    } finally {
      fxLoading.value = false
    }
  }
  return {
    activeTab,
    busy,
    errorText,
    statusText,
    selectedSeed,
    ei,
    eiLines,
    sepa,
    sepaTxs,
    dun,
    chart,
    mapCategory,
    mapTaxRule,
    fxSnapshot,
    fxLoading,
    fxAmount,
    fxFrom,
    fxTo,
    seedItems,
    sellerIban,
    debtorIban,
    debtorBic,
    eiTotals,
    sepaSum,
    dunPreview,
    dunRows,
    currentMap,
    mapSelects: computed(() => [
      {
        label: 'Kontenrahmen',
        val: chart.value,
        items: CHART_OF_ACCOUNTS_OPTIONS,
        set: (v: string) => (chart.value = v as ChartOfAccounts),
      },
      {
        label: 'Kategorie',
        val: mapCategory.value,
        items: BOOKING_CATEGORY_OPTIONS,
        set: (v: string) => (mapCategory.value = v as BookingCategory),
      },
      {
        label: 'Steuerregel',
        val: mapTaxRule.value,
        items: TAX_RULE_OPTIONS,
        set: (v: string) => (mapTaxRule.value = v as TaxRule),
      },
    ]),
    mapBadges: computed(() => [
      { label: `Konto ${currentMap.value.account}`, color: 'primary' as const },
      { label: `Gegen ${currentMap.value.contraAccount}`, color: 'neutral' as const },
      { label: `BU ${currentMap.value.buKey || '—'}`, color: 'info' as const },
    ]),
    fxBadgeText: computed(() =>
      fxSnapshot.value
        ? `${fxSnapshot.value.source === 'ecb_live' ? 'Live' : 'Fallback'} · ${fxSnapshot.value.as_of}`
        : '',
    ),
    fxRatesList: computed(() =>
      fxSnapshot.value
        ? Object.values(fxSnapshot.value.rates).map((r) => ({
            currency: r.currency,
            label: `${r.currency} ${r.rate_str}`,
          }))
        : [],
    ),
    fxSelects: computed(() => [
      { label: 'Von', val: fxFrom.value, set: (v: string) => (fxFrom.value = v) },
      { label: 'Nach', val: fxTo.value, set: (v: string) => (fxTo.value = v) },
    ]),
    fxResultText: computed(() =>
      fxResult.value ? formatCentsDe(fxResult.value.outputCents, fxResult.value.to) : '—',
    ),
    fxItems,
    fxResult,
    statusAlerts: computed(() => [
      ...(errorText.value ? [{ color: 'error' as const, role: 'alert', title: errorText.value }] : []),
      ...(statusText.value ? [{ color: 'success' as const, role: 'status', title: statusText.value }] : []),
    ]),
    eiTotalsText: computed(
      () =>
        `Netto ${formatCentsDe(eiTotals.value.netCents, ei.currency)} · USt ${formatCentsDe(eiTotals.value.vatCents, ei.currency)} · Brutto ${formatCentsDe(eiTotals.value.grossCents, ei.currency)}`,
    ),
    sepaSumText: computed(() => `${sepaTxs.value.length} Posten · ${formatCentsDe(sepaSum.value, 'EUR')}`),
    debtorIbanText: computed(() =>
      debtorIban.value
        ? debtorIban.value.valid
          ? `OK (${debtorIban.value.countryCode})`
          : debtorIban.value.reason
        : '',
    ),
    sellerIbanText: computed(() =>
      sellerIban.value ? (sellerIban.value.valid ? 'IBAN OK' : 'IBAN ungültig') : '',
    ),
    partyCards: computed(() => [
      {
        title: 'Verkäufer',
        fields: EINVOICE_SELLER_FIELDS,
        badge: sellerIban.value
          ? {
              color: (sellerIban.value.valid ? 'success' : 'error') as 'success' | 'error',
              label: sellerIban.value.valid ? 'IBAN OK' : 'IBAN ungültig',
            }
          : null,
      },
      { title: 'Empfänger', fields: EINVOICE_BUYER_FIELDS, badge: null },
    ]),
    debtorBicText: computed(() =>
      debtorBic.value ? (debtorBic.value.valid ? 'BIC OK' : debtorBic.value.reason) : '',
    ),
    sepaCheckFields: computed(() => [
      {
        label: 'IBAN',
        val: sepa.debtorIban,
        set: (v: string) => (sepa.debtorIban = v),
        check: debtorIban.value,
        text: debtorIban.value
          ? debtorIban.value.valid
            ? `OK (${debtorIban.value.countryCode})`
            : debtorIban.value.reason
          : '',
      },
      {
        label: 'BIC opt.',
        val: sepa.debtorBic,
        set: (v: string) => (sepa.debtorBic = v),
        check: debtorBic.value,
        text: debtorBic.value ? (debtorBic.value.valid ? 'BIC OK' : debtorBic.value.reason) : '',
      },
    ]),
    addLine: () => (eiLines.value = [...eiLines.value, createEmptyLine(eiLines.value.length + 1)]),
    removeLine: (idx: number) => (eiLines.value = eiLines.value.filter((_, i) => i !== idx)),
    addTx: () => (sepaTxs.value = [...sepaTxs.value, createEmptyTransfer(sepaTxs.value.length + 1)]),
    removeTx: (idx: number) => (sepaTxs.value = sepaTxs.value.filter((_, i) => i !== idx)),
    txIbanValid: (iban: string) => validateIbanMod97(iban).valid,
    applySeed,
    setEi: (key: keyof EinvoiceDraft, val: string) => {
      if (key === 'format') ei.format = val === 'zugferd' ? 'zugferd' : 'xrechnung'
      else if (key === 'typeCode') ei.typeCode = val === '381' ? '381' : '380'
      else ei[key] = val
    },
    setDun: (key: keyof DunningDraft, val: string) => {
      if (key === 'customerType') dun.customerType = val === 'consumer' ? 'consumer' : 'business'
      else if (key === 'stage') dun.stage = val as DunningDraft['stage']
      else if (key === 'b2bFlatFee') dun.b2bFlatFee = val === 'true'
      else dun[key] = val
    },
    patchLine: (idx: number, key: keyof EinvoiceLineDraft, val: string) => {
      eiLines.value = eiLines.value.map((l, i) =>
        i !== idx ? l : key === 'taxRule' ? { ...l, taxRule: val as TaxRule } : { ...l, [key]: val },
      )
    },
    patchTx,
    loadFx,
    sendEinvoice: () =>
      void run(
        () =>
          downloadEinvoiceDocument({ ...opts.getAuth(), payload: buildEinvoicePayload(ei, eiLines.value) }),
        'E-Rechnung heruntergeladen.',
      ),
    sendSepa: () =>
      void run(
        () => downloadSepaBatchXml({ ...opts.getAuth(), batch: buildSepaPayload(sepa, sepaTxs.value) }),
        'SEPA-XML heruntergeladen.',
      ),
    sendDunning: () =>
      void run(
        () => downloadDunningNoticePdf({ ...opts.getAuth(), payload: buildDunningPayload(dun) }),
        'Mahnungs-PDF heruntergeladen.',
      ),
  }
}
