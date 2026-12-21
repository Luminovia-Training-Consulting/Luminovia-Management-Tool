export const company = '7ae903a3-b653-436a-9b99-197510f09acf',
  invoice = 'a22850b5-48a5-43e9-8c37-94fd2d6c760a',
  version = '3c3cf8cb-ee75-4115-b275-6282448d1640'
const at = '2025-03-04T10:00:00Z'
export const access = {
  can_export_all_lecturers: true,
  can_export_customer: true,
  can_manage_customer_invoices: true,
  can_review_company_invoice_intakes: true,
}
export const common = {
  id: invoice,
  organisation_id: company,
  organisation_name: 'Nord',
  document_id: company,
  document_version_id: version,
  currency: 'EUR',
  number: 'R-100',
  issued_on: '2026-03-04',
  due_on: '2026-04-04',
  difference_reason: null,
} as const
export const ledger = {
  ...common,
  kind: 'customer_invoice',
  status: 'registered',
  document_sha256: 'a'.repeat(64),
  recorded_total: '50.00',
  paid_total: '0.00',
  outstanding_total: '50.00',
  accepted_charge_total: null,
  assignments: [],
  payments: [],
  credit_note_reference: null,
  tax: { status: 'not_recorded', net: null, gross: null, vat_amount: null, vat_rate: null },
  created_at: at,
}
export const snapshot = {
  schema_version: 'luminovia.accounting/1',
  source: 'customer',
  created_at: at,
  id: version,
  sha256: 'b'.repeat(64),
  invoices: [ledger],
}
export const intake = {
  ...common,
  review_reason: null,
  pdf_name: 'Invoice.pdf',
  version: 7,
  submitted_at: at,
  reviewed_at: null,
  total_amount: '50.00',
  accepted_amount: '40.00',
  status: 'pending' as const,
  agreements: [],
  invoice_id: null,
}
export const reportAccess = {
  personal: true,
  staff: true,
  time_zone: 'Europe/Berlin',
  organisations: [
    { id: version, name: 'Privat', company: false },
    { id: company, name: 'Nord', company: true },
  ],
}
export const learning = {
  time_zone: 'Europe/Berlin',
  totals: {
    courses: 0,
    upcoming: 0,
    participants: 0,
    enrolments: 0,
    completions: 0,
    certificates: 0,
    sessions: 0,
    minutes: 0,
    present: 0,
    excused: 0,
    absent: 0,
  },
  months: [{ month: '2026-01-01', finished: 0, upcoming: 0, enrolments: 0, completions: 0 }],
  courses: [],
}

const amounts = {
  past_net: null,
  future_net: null,
  past_gross: 120,
  future_gross: 55,
  missing_gross: 0,
  known_platform_margin: null,
  lecturer_cash: null,
  customer_cash: 120,
}
export const analytics = {
  time_zone: 'Europe/Berlin',
  can_model_pipeline: false,
  months: [
    {
      month: '2026-01-01',
      history: true,
      forecast: true,
      past_assignments: 3,
      future_assignments: 2,
      past_minutes: 120,
      future_minutes: 80,
      open_positions: null,
      currencies: { EUR: amounts, AUD: amounts },
    },
  ],
}
export const companyAccess = {
  ...reportAccess,
  organisations: reportAccess.organisations.map((org) => ({ ...org, time_zone: 'Europe/Berlin' })),
}

export const customerBalances = {
  invoice_id: invoice,
  currency: 'EUR',
  can_manage: false,
  original_total: '50.00',
  credit_total: '0.00',
  net_total: '50.00',
  received_total: '0.00',
  refunded_total: '0.00',
  retained_total: '0.00',
  outstanding_total: '50.00',
  refund_due_total: '0.00',
  status: 'open',
  credit_applications: null,
  refunds: null,
}
export const staffBalances = {
  ...customerBalances,
  can_manage: true,
  credit_applications: [],
  refunds: [],
  payments: [],
}
export const profile = { id: version, display_name: 'Ada Beispiel' }
const bucket = {
  assignments: 1,
  sessions: 2,
  teaching_minutes: 120,
  currencies: [
    {
      currency: 'EUR',
      confirmed_fee: '35.00',
      invoiced: '25.00',
      outstanding: '5.00',
      paid: '20.00',
      gross: '50.00',
      platform: '15.00',
      missing_gross: 0,
      invoice_count: 1,
    },
  ],
}
export const staffReport = {
  lecturer: profile,
  time_zone: 'Europe/Berlin',
  can_gross: true,
  totals: bucket,
  months: [{ ...bucket, month: '2026-03-01' }],
}
export const assignment = {
  claim_id: invoice,
  job_id: company,
  title: 'Grundlagen',
  starts_at: at,
  ends_at: '2025-03-04T12:00:00Z',
  sessions: 2,
  teaching_minutes: 120,
  state: 'completed',
  currency: 'EUR',
  confirmed_fee: '35.00',
  gross: '50.00',
  platform: '15.00',
  company_internal: false,
  fee_in_period: true,
}
export const staffPage = {
  can_gross: true,
  items: [assignment],
  summary: { assignments: 1, upcoming: 0, in_progress: 0, completed: 1, currencies: bucket.currencies },
  next_cursor: null,
}

export const seriesOptions = {
  claim_id: invoice,
  currency: 'EUR',
  ceiling: 150,
  credited: 25,
  can_interim: true,
  can_final: false,
  contracts: [{ id: version, version: 3, kind: 'master', effective_from: at }],
  approvals: [],
}
export const seriesEarning = {
  claim_id: invoice,
  job_id: company,
  lecturer_id: version,
  title: 'Grundlagen',
  lecturer_name: 'Ada',
  currency: 'EUR',
  total_amount: 150,
  stage: 'completed',
  invoice_eligible_at: at,
  invoice_review_required: false,
  invoice_review_status: null,
  invoice_review_note: null,
}
export const forecast = {
  from: '2026-03-01',
  until: '2026-04-01',
  time_zone: 'Europe/Berlin',
  pipeline_probability: 0,
  gross_authorized: true,
  payment_basis: 'lecturer_invoice_payment_records',
  months: [
    {
      month: '2026-03-01',
      currency: 'EUR',
      accepted_lecturer_cost: 100,
      accepted_gross_known: 130,
      accepted_margin_known: null,
      priced_lecturer_cost: 80,
      unknown_gross_claims: 1,
      pipeline_lecturer_cost_known: 0,
      pipeline_gross_known: 0,
      lecturer_invoice_payments: 25,
    },
  ],
}
