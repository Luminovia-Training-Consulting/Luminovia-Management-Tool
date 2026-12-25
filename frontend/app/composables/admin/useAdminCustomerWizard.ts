import { computed, ref, shallowRef, watch } from 'vue'
import { z } from 'zod'
import {
  academyCustomerDraftSchema,
  type AcademyCustomerDraft,
} from '../../../shared/branding/academy-customer-draft-schema'
import { adminFailure, brandColorPresets, type AdminContext } from '~/lib/admin'
import {
  type Setup,
  customerCompanies,
  customerIssue,
  parseCustomerDraft,
  readCustomer,
  readCustomerFile,
  saveCustomer,
} from '~/lib/admin-brand'
import { saveBlob } from '~/lib/document-download'
import { assertCurrent } from '~/lib/portal-setup'
import { selectItem } from '~/lib/select-items'
import { abortSignalAny } from '~/lib/abort-signal'
import { safeRandomUuid } from '~/lib/random-uuid'

export const CUSTOMER_DRAFT_MAX_CHARS = 65_536
export const CUSTOMER_DRAFT_MAX_API_RPM = 0xffff_ffff
export const CUSTOMER_THEME_COLOR_RE = /^#[0-9a-fA-F]{6}$/

export type WizardStepId = 'brand' | 'target' | 'assets' | 'support' | 'review'
export type DraftFieldMode = 'string' | 'nullable-string' | 'optional-string' | 'number'

export interface WizardStepMeta {
  value: WizardStepId
  title: string
  description: string
  icon: string
  slot: WizardStepId
}

export const WIZARD_STEPS: readonly WizardStepMeta[] = [
  {
    value: 'brand',
    title: 'Marke & Identität',
    description: 'Name, Farben & Sprache',
    icon: 'i-lucide-palette',
    slot: 'brand',
  },
  {
    value: 'target',
    title: 'Domain & Zielsystem',
    description: 'Origin, TLS & Host',
    icon: 'i-lucide-globe',
    slot: 'target',
  },
  {
    value: 'assets',
    title: 'Assets & Freigabe',
    description: 'Medienreferenz & Vorschau',
    icon: 'i-lucide-image',
    slot: 'assets',
  },
  {
    value: 'support',
    title: 'Support & Lizenz',
    description: 'Admin, SLA & Limits',
    icon: 'i-lucide-shield-check',
    slot: 'support',
  },
  {
    value: 'review',
    title: 'Vorschau & Bestätigung',
    description: 'Prüfung & Speicherung',
    icon: 'i-lucide-clipboard-check',
    slot: 'review',
  },
] as const

export const purposeItems = [
  selectItem('Kunde (customer)', 'customer'),
  selectItem('Probe (rehearsal)', 'rehearsal'),
]
export const themeItems = [
  selectItem('Hell (light)', 'light'),
  selectItem('Dunkel (dark)', 'dark'),
  selectItem('System (system)', 'system'),
]
export const localeItems = [selectItem('Deutsch (de)', 'de'), selectItem('Englisch (en)', 'en')]
export const editionItems = [
  selectItem('Selbst betrieben (customer-self-hosted)', 'customer-self-hosted'),
  selectItem('Verwaltet (customer-managed)', 'customer-managed'),
]
export const domainStatusItems = [
  selectItem('Ausstehend (temporary-pending)', 'temporary-pending'),
  selectItem('Verifiziert (verified-by-operator)', 'verified-by-operator'),
]
export const tlsItems = [
  selectItem('ACME (acme)', 'acme'),
  selectItem('Durch Betrieb (operator-terminated)', 'operator-terminated'),
]
export const smtpModeItems = [
  selectItem('Aufzeichnen (capture)', 'capture'),
  selectItem('Anbieter (provider)', 'provider'),
]
export const lmsPackageItems = [
  selectItem('Nicht festgelegt (Standard)', ''),
  selectItem('Standard (standard)', 'standard'),
  selectItem('Premium (premium)', 'premium'),
]

export function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === 'object' && value !== null && !Array.isArray(value)
}

export function createCustomerDraftScaffold(companyName?: string): Record<string, unknown> {
  const label = (companyName ?? '').trim().slice(0, 120) || 'Musterakademie GmbH'
  const short = label.split(/\s+/)[0]?.slice(0, 20) || 'Akademie'
  return {
    version: 1,
    request_id: safeRandomUuid().toLowerCase(),
    purpose: 'rehearsal',
    legal_customer_name: label,
    branding: {
      name: label.slice(0, 72),
      short_name: short,
      theme: 'light',
      theme_color: brandColorPresets[0].value,
      approved_assets_reference: 'brand-assets-v1',
    },
    initial_administrator: {
      email: 'admin@example.org',
      username: null,
    },
    target: {
      edition: 'customer-self-hosted',
      portal_origin: 'https://academy.example.org',
      domain_status: 'temporary-pending',
      runtime_directory: '/srv/academy-customer',
      host_reference: 'host-01',
      data_region: 'eu-central-1',
      tls: 'acme',
    },
    preferences: {
      locale: 'de',
      time_zone: 'Europe/Berlin',
    },
    smtp_mode: 'capture',
    backup_retention_days: 30,
    support: {
      agreement_reference: 'sla-standard-v1',
      contact_email: 'support@example.org',
    },
    licence: {
      release_commit: '0123456789abcdef0123456789abcdef01234567',
      limits: {
        seat_count: 100,
        storage_bytes: 10_737_418_240,
        api_requests_per_minute: 120,
      },
    },
  }
}

export function readDraftField(source: Record<string, unknown> | null, path: readonly string[]): string {
  let cursor: unknown = source
  for (const key of path) {
    if (!isRecord(cursor)) return ''
    cursor = cursor[key]
  }
  return cursor === undefined || cursor === null ? '' : String(cursor)
}

export function updateDraftField(
  source: Record<string, unknown> | null,
  path: readonly string[],
  rawValue: string,
  mode: DraftFieldMode = 'string',
): string | null {
  if (!source || path.length === 0) return null
  const base = structuredClone(source)
  let cursor: Record<string, unknown> = base
  for (let i = 0; i < path.length - 1; i++) {
    const key = path[i]!
    const next = cursor[key]
    if (!isRecord(next)) {
      const created: Record<string, unknown> = {}
      cursor[key] = created
      cursor = created
    } else {
      cursor = next
    }
  }
  const leaf = path.at(-1)!
  if (mode === 'optional-string') {
    if (!rawValue) {
      delete cursor[leaf]
    } else {
      cursor[leaf] = rawValue
    }
  } else if (mode === 'nullable-string') {
    cursor[leaf] = rawValue.trim() === '' ? null : rawValue
  } else if (mode === 'number') {
    cursor[leaf] = rawValue.trim() === '' ? null : Number(rawValue)
  } else {
    cursor[leaf] = rawValue
  }
  return JSON.stringify(base, null, 2)
}

export function formatBytesReadable(raw: string): string {
  const bytes = Number(raw)
  if (!raw.trim() || !Number.isFinite(bytes) || bytes <= 0) return ''
  const units = ['B', 'KiB', 'MiB', 'GiB', 'TiB'] as const
  let value = bytes
  let idx = 0
  while (value >= 1024 && idx < units.length - 1) {
    value /= 1024
    idx += 1
  }
  if (idx === 0) return `${Math.round(value)} B`
  return `${value.toLocaleString('de-DE', { minimumFractionDigits: 2, maximumFractionDigits: 2 })} ${units[idx]}`
}

export function safeThemeColor(raw: string): string {
  const trimmed = raw.trim()
  return CUSTOMER_THEME_COLOR_RE.test(trimmed) ? trimmed.toLowerCase() : brandColorPresets[0].value
}

function stepForPath(pathKey: string): WizardStepId {
  if (
    pathKey === 'purpose' ||
    pathKey === 'legal_customer_name' ||
    pathKey === 'request_id' ||
    pathKey === 'version' ||
    pathKey.startsWith('preferences.') ||
    (pathKey.startsWith('branding.') && pathKey !== 'branding.approved_assets_reference')
  ) {
    return 'brand'
  }
  if (pathKey.startsWith('target.')) return 'target'
  if (pathKey === 'branding.approved_assets_reference') return 'assets'
  if (
    pathKey.startsWith('initial_administrator.') ||
    pathKey.startsWith('support.') ||
    pathKey.startsWith('licence.') ||
    pathKey === 'smtp_mode' ||
    pathKey === 'backup_retention_days'
  ) {
    return 'support'
  }
  return 'review'
}

/** Operator-facing hints mapped by field path and issue code without echoing user input. */
export function safeFieldErrorMessage(issue: z.ZodIssue): string {
  const pathKey = issue.path.join('.')
  if (pathKey === 'branding.theme_color') return 'Raute und genau 6 Hexadezimalstellen erforderlich.'
  if (pathKey === 'target.portal_origin')
    return 'Gültige HTTPS-Domain angeben (keine Hersteller- oder bei „customer“ lokale/Beispiel-Domain).'
  if (pathKey === 'target.runtime_directory')
    return 'Absoluten Pfad ohne reservierte Installationsverzeichnisse angeben.'
  if (pathKey === 'preferences.time_zone') return 'Gültige IANA-Zeitzone angeben (z. B. Europe/Berlin).'
  if (pathKey === 'initial_administrator.email' || pathKey === 'support.contact_email')
    return 'Gültige E-Mail-Adresse angeben (max. 254 Zeichen).'
  if (pathKey === 'initial_administrator.username')
    return 'Optional: 3–32 Kleinbuchstaben, Ziffern, Punkt, Unterstrich oder Bindestrich.'
  if (pathKey === 'licence.release_commit')
    return '40-stelligen hexadezimalen Git-Commit (nicht nur Nullen) angeben.'
  if (pathKey === 'request_id') return 'Gültige UUIDv4 erforderlich.'
  if (pathKey === 'legal_customer_name' || pathKey === 'branding.name' || pathKey === 'branding.short_name')
    return 'Pflichtfeld ohne Steuerzeichen oder spitze Klammern.'
  if (
    pathKey === 'branding.approved_assets_reference' ||
    pathKey === 'target.host_reference' ||
    pathKey === 'support.agreement_reference'
  )
    return 'Gültige Referenz angeben (Start mit Buchstabe/Ziffer, max. 120 Zeichen).'
  if (pathKey === 'target.data_region') return 'Gültige Regionskennung angeben (max. 63 Zeichen).'
  if (pathKey === 'licence.limits.api_requests_per_minute')
    return `Positive Ganzzahl bis ${CUSTOMER_DRAFT_MAX_API_RPM.toLocaleString('de-DE')} angeben.`
  if (
    pathKey === 'backup_retention_days' ||
    pathKey === 'licence.limits.seat_count' ||
    pathKey === 'licence.limits.storage_bytes'
  )
    return 'Positive Ganzzahl erforderlich.'
  if (issue.code === 'unrecognized_keys') return 'Unbekannte Eigenschaften im JSON-Objekt vorhanden.'
  return `Ungültiger Wert (${issue.code}).`
}

export interface CustomerDraftAnalysis {
  parsedObject: Record<string, unknown> | null
  syntaxError: string
  charCount: number
  byteCount: number
  sizePercent: number
  sizeTone: 'success' | 'warning' | 'error'
  overLimit: boolean
  validated: AcademyCustomerDraft | null
  schemaIssue: string
  fieldErrors: Record<string, string>
  stepErrorCounts: Record<WizardStepId, number>
}

export function analyzeCustomerDraft(draftText: string): CustomerDraftAnalysis {
  const charCount = draftText.length
  const byteCount = new TextEncoder().encode(draftText).byteLength
  const sizePercent = Math.min(100, Math.round((charCount / CUSTOMER_DRAFT_MAX_CHARS) * 100))
  const overLimit = charCount > CUSTOMER_DRAFT_MAX_CHARS
  const sizeTone: 'success' | 'warning' | 'error' = overLimit
    ? 'error'
    : charCount >= CUSTOMER_DRAFT_MAX_CHARS * 0.75
      ? 'warning'
      : 'success'
  const stepErrorCounts: Record<WizardStepId, number> = {
    brand: 0,
    target: 0,
    assets: 0,
    support: 0,
    review: 0,
  }
  const fieldErrors: Record<string, string> = {}

  if (!draftText.trim()) {
    return {
      parsedObject: null,
      syntaxError: '',
      charCount,
      byteCount,
      sizePercent,
      sizeTone,
      overLimit,
      validated: null,
      schemaIssue: '',
      fieldErrors,
      stepErrorCounts,
    }
  }

  let raw: unknown
  try {
    raw = JSON.parse(draftText)
  } catch (cause) {
    return {
      parsedObject: null,
      syntaxError: customerIssue(cause),
      charCount,
      byteCount,
      sizePercent,
      sizeTone,
      overLimit,
      validated: null,
      schemaIssue: '',
      fieldErrors,
      stepErrorCounts,
    }
  }

  const parsedObject = isRecord(raw) ? raw : null
  if (overLimit) {
    const sizeMessage = customerIssue(new Error('size'))
    stepErrorCounts.review += 1
    return {
      parsedObject,
      syntaxError: '',
      charCount,
      byteCount,
      sizePercent,
      sizeTone,
      overLimit,
      validated: null,
      schemaIssue: sizeMessage,
      fieldErrors,
      stepErrorCounts,
    }
  }

  const result = academyCustomerDraftSchema.safeParse(raw)
  if (result.success) {
    return {
      parsedObject,
      syntaxError: '',
      charCount,
      byteCount,
      sizePercent,
      sizeTone,
      overLimit,
      validated: result.data,
      schemaIssue: '',
      fieldErrors,
      stepErrorCounts,
    }
  }

  for (const issue of result.error.issues) {
    const pathKey = issue.path.join('.') || '$'
    if (!fieldErrors[pathKey]) {
      fieldErrors[pathKey] = safeFieldErrorMessage(issue)
      stepErrorCounts[stepForPath(pathKey)] += 1
    }
  }
  return {
    parsedObject,
    syntaxError: '',
    charCount,
    byteCount,
    sizePercent,
    sizeTone,
    overLimit,
    validated: null,
    schemaIssue: customerIssue(result.error),
    fieldErrors,
    stepErrorCounts,
  }
}

export function useAdminCustomerWizard(getCtx: () => AdminContext) {
  const companies = shallowRef<Awaited<ReturnType<typeof customerCompanies>>>()
  const id = ref('')
  const current = shallowRef<Setup>()
  const draft = ref('')
  const proposal = shallowRef<ReturnType<typeof parseCustomerDraft>>()
  const failed = ref<'unavailable' | 'denied'>()
  const busy = ref(false)
  const message = ref('')
  const messageTone = ref<'success' | 'destructive' | 'info'>('info')
  const retry = ref(0)
  const activeStep = ref<WizardStepId>('brand')
  const expertMode = ref(false)

  const analysis = computed(() => analyzeCustomerDraft(draft.value))

  const companyItems = computed(() => [
    selectItem('Bitte auswählen', ''),
    ...(companies.value ?? []).map((company) => selectItem(company.name, company.id)),
  ])

  const stepperItems = computed(() =>
    WIZARD_STEPS.map((step) => {
      const errorCount = analysis.value.stepErrorCounts[step.value]
      return {
        ...step,
        description:
          errorCount > 0 ? `${errorCount} ${errorCount === 1 ? 'Hinweis' : 'Hinweise'}` : step.description,
      }
    }),
  )

  const activeStepIndex = computed(() => WIZARD_STEPS.findIndex((step) => step.value === activeStep.value))

  function setField(path: readonly string[], rawValue: string, mode: DraftFieldMode = 'string') {
    const next = updateDraftField(analysis.value.parsedObject, path, rawValue, mode)
    if (next !== null) draft.value = next
  }

  function regenerateRequestId() {
    setField(['request_id'], safeRandomUuid().toLowerCase(), 'string')
  }

  function insertScaffold() {
    const selectedCompany = companies.value?.find((entry) => entry.id === id.value)
    draft.value = JSON.stringify(createCustomerDraftScaffold(selectedCompany?.name), null, 2)
    activeStep.value = 'brand'
    message.value = 'Starter-Vorlage eingefügt. Bitte Platzhalterwerte vor der Prüfung anpassen.'
    messageTone.value = 'info'
  }

  function formatDraftJson() {
    if (!analysis.value.parsedObject) return
    draft.value = JSON.stringify(analysis.value.parsedObject, null, 2)
  }

  function goPrevStep() {
    if (activeStepIndex.value > 0) activeStep.value = WIZARD_STEPS[activeStepIndex.value - 1]!.value
  }

  function goNextStep() {
    if (activeStepIndex.value >= 0 && activeStepIndex.value < WIZARD_STEPS.length - 1) {
      activeStep.value = WIZARD_STEPS[activeStepIndex.value + 1]!.value
    }
  }

  watch(
    [id, retry],
    async ([, nextRetry], prev, cleanup) => {
      const ctrl = new AbortController()
      cleanup(() => ctrl.abort())
      const parentCtx = getCtx()
      const ctx = { ...parentCtx, signal: abortSignalAny([ctrl.signal, parentCtx.signal]) }
      const shouldReloadCompanies = !companies.value || (prev !== undefined && prev[1] !== nextRetry)
      failed.value = undefined
      current.value = proposal.value = undefined
      draft.value = message.value = ''
      messageTone.value = 'info'
      activeStep.value = 'brand'
      try {
        if (shouldReloadCompanies) {
          const nextCompanies = await customerCompanies(ctx)
          if (ctx.signal.aborted) return
          companies.value = nextCompanies
        }
        if (!id.value || ctx.signal.aborted) return
        const result = await readCustomer(ctx, id.value)
        if (ctx.signal.aborted) return
        current.value = result
        draft.value = result.settings ? JSON.stringify(result.settings, null, 2) : ''
      } catch (cause) {
        if (!ctx.signal.aborted) failed.value = adminFailure(cause)
      }
    },
    { immediate: true },
  )

  async function inspect(file?: File) {
    if (!current.value || busy.value) return
    const ctx = getCtx()
    busy.value = true
    message.value = ''
    try {
      const next = file ? await readCustomerFile(file) : parseCustomerDraft(draft.value)
      await assertCurrent(ctx.client, ctx.session)
      ctx.signal.throwIfAborted()
      if (file) draft.value = JSON.stringify(next, null, 2)
      proposal.value = next
      activeStep.value = 'review'
      message.value = 'Entwurf formal gültig. Bitte prüfe die Zusammenfassung und bestätige.'
      messageTone.value = 'success'
    } catch (cause) {
      message.value = customerIssue(cause)
      messageTone.value = 'destructive'
    } finally {
      busy.value = false
    }
  }

  async function submit() {
    if (!current.value || busy.value) return
    const ctx = getCtx()
    message.value = ''
    if (!proposal.value) return inspect()
    busy.value = true
    try {
      current.value = await saveCustomer(ctx, id.value, current.value, proposal.value)
      draft.value = JSON.stringify(current.value.settings, null, 2)
      message.value = 'Entwurf gespeichert.'
      messageTone.value = 'success'
    } catch (cause) {
      message.value = customerIssue(cause)
      messageTone.value = 'destructive'
    } finally {
      proposal.value = undefined
      busy.value = false
    }
  }

  async function download() {
    const selected = id.value
    const snapshot = current.value
    if (busy.value || !selected || !snapshot?.settings) return
    const ctx = getCtx()
    busy.value = true
    try {
      const confirmed = await readCustomer(ctx, selected)
      if (!confirmed.settings || confirmed.revision !== snapshot.revision) throw new Error('changed')
      await assertCurrent(ctx.client, ctx.session)
      ctx.signal.throwIfAborted()
      if (selected !== id.value || snapshot !== current.value) throw new Error('changed')
      saveBlob(
        new Blob([JSON.stringify(confirmed.settings, null, 2)], { type: 'application/json' }),
        'Kundeneinrichtung.json',
      )
    } catch (cause) {
      message.value = 'EXPORT_FAILED · ' + customerIssue(cause)
      messageTone.value = 'destructive'
    } finally {
      busy.value = false
    }
  }

  return {
    companies,
    companyItems,
    id,
    current,
    draft,
    proposal,
    failed,
    busy,
    message,
    messageTone,
    retry,
    activeStep,
    activeStepIndex,
    expertMode,
    analysis,
    stepperItems,
    setField,
    regenerateRequestId,
    insertScaffold,
    formatDraftJson,
    goPrevStep,
    goNextStep,
    inspect,
    submit,
    download,
  }
}
