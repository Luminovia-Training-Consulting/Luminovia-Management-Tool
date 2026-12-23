import {
  courseJsonParallelGroups,
  defaultSynthesizedOfferTerms,
  type CourseJsonBatchSelection,
  type CourseJsonBatchReadyEntry,
  type CourseJsonLecturerSelection,
} from '../../shared/courses/course-json-batch'
import {
  courseJsonMatchCandidates,
  getCourseJsonTimingIssue,
  type CourseJsonImportResult,
} from '../../shared/courses/course-json-import-review'
import {
  courseJsonNeedsMeeting,
  courseJsonRequiresCompany,
  companyCourseJsonRejection,
  courseJsonOfferTotal,
  courseJsonPublicationIssue,
  isCourseJsonPdfMaterial,
  type CourseJsonPackage,
} from '../../shared/courses/course-json-package'
import type { CourseJsonExistingMatch } from '../../shared/courses/course-json-batch-existing'
import { labels } from '../../shared/courses/labels'
import type { ExchangeScope } from './course-exchange'
import type { ExchangeDiagnostic } from './exchange-errors'
import type { ReviewEntry } from './exchange-inspect'
import { formatCurrencyDe, formatDateTimeDe, getDateTimeFormatter } from './format-cache'

export const NO_COMPANY_VALUE = '__none__'

export type ExchangeAction = 'skip' | 'draft' | 'publish' | 'assign'
export type ExchangeAssignee = CourseJsonLecturerSelection
export type Destination = { id: string; name: string }
export type Access = {
  scope: ExchangeScope
  offers: boolean
  companies: Destination[]
}
export type RowState = {
  status: 'ready' | 'pending' | 'saving' | 'failed' | 'imported'
  issue?: ExchangeDiagnostic
  receipt?: CourseJsonImportResult
  requestId?: string
}
export type ReviewRow = {
  key: string
  name: string
  title: string
  description: string
  period?: string
  amount?: string
  topicNames: string[]
  attachments: string[]
  skippedPdfs: string[]
  issue?: ExchangeDiagnostic
  publishHint?: string
  requiresCompany?: boolean
  hasPackage?: boolean
  hasRun?: boolean
  offer?: boolean
  canSynthesizeOffer?: boolean
  canPublish?: boolean
  canAssign?: boolean
  sourceCompany?: string | null
  companyId?: string | null
  companyName?: string | null
  companyMismatch?: boolean
  person?: string
  selectedAssignee?: ExchangeAssignee | null
  effectiveAssigneeName?: string
  requiredAssignment?: boolean
  matches: CourseJsonExistingMatch[]
  parallel?: string
}

export function resolveRowCompany(
  key: string,
  companyOverrides: Record<string, string> | undefined,
  globalCompany: string | null | undefined,
): string | null {
  if (companyOverrides && Object.hasOwn(companyOverrides, key)) {
    const value = companyOverrides[key]
    if (value === NO_COMPANY_VALUE) return null
    if (value) return value
  }
  return globalCompany || null
}

export function matchUnambiguousCompanyId(
  organisationName: string | null | undefined,
  companies: readonly Destination[],
): string | undefined {
  if (!organisationName) return undefined
  const normalized = organisationName.trim().toLocaleLowerCase('de')
  if (!normalized) return undefined
  const found = companies.filter((c) => c.name.trim().toLocaleLowerCase('de') === normalized)
  return found.length === 1 ? found[0]!.id : undefined
}

function schedule(entry: CourseJsonBatchReadyEntry) {
  const { run } = entry.packageData
  if (!run?.sessions.length) return
  const starts = Math.min(...run.sessions.map((s) => Date.parse(s.starts_at)))
  const ends = Math.max(...run.sessions.map((s) => Date.parse(s.ends_at)))
  const format = getDateTimeFormatter('de-DE', {
    dateStyle: 'medium',
    timeStyle: 'short',
    timeZone: run.time_zone,
  })
  return format.formatRange(starts, ends) + ' · ' + run.time_zone
}

function runHasFutureStart(run: NonNullable<CourseJsonPackage['run']>) {
  if (!run.sessions.length) return false
  return Math.min(...run.sessions.map((s) => Date.parse(s.starts_at))) > Date.now()
}

export function localReview(
  entries: ReviewEntry[],
  access: Access,
  company: string | null,
  companyOverrides?: Record<string, string>,
  assigneeOverrides?: Record<string, ExchangeAssignee | null>,
) {
  const inputs = new Map<string, CourseJsonBatchReadyEntry>()
  const rows: ReviewRow[] = entries.map((entry) => {
    const base: ReviewRow = {
      key: entry.key,
      name: entry.name,
      title: entry.name,
      description: '',
      matches: [],
      topicNames: [],
      attachments: [],
      skippedPdfs: [],
      hasPackage: entry.status !== 'invalid',
    }
    if (entry.status === 'invalid') return { ...base, issue: entry.diagnostic }
    const data = entry.packageData
    const { course, offer, materials, run } = data
    base.title = offer?.title ?? course.title
    base.sourceCompany = data.organisation_name ?? null
    base.description = [
      data.organisation_name,
      run ? (run.sessions.length === 1 ? '1 Termin' : run.sessions.length + ' Termine') : 'Vorlage',
    ]
      .filter(Boolean)
      .join(' · ')
    if (entry.status === 'duplicate')
      return {
        ...base,
        issue: {
          code: 'DUPLICATE_FILE',
          message: 'Gleicher Inhalt wie ' + entry.firstFilename + '. Die Datei wird nur einmal importiert.',
        },
      }
    const rowCompanyId = resolveRowCompany(entry.key, companyOverrides, company)
    const targetCompany = rowCompanyId ? access.companies.find((c) => c.id === rowCompanyId) : undefined
    const companyMismatch = Boolean(
      data.organisation_name &&
      targetCompany &&
      data.organisation_name.trim().toLocaleLowerCase('de') !==
        targetCompany.name.trim().toLocaleLowerCase('de'),
    )
    const quote = courseJsonOfferTotal(data)
    const issue =
      (access.scope === 'company'
        ? companyCourseJsonRejection(data)
        : offer && !access.offers
          ? 'needsOfferPermission'
          : undefined) ??
      getCourseJsonTimingIssue(data) ??
      (quote && 'issue' in quote ? quote.issue : undefined)
    const publish = courseJsonPublicationIssue(data)
    const mandatory = offer?.publication === 'recorded' || !!offer?.internal_customer_price
    if (issue) base.issue = { code: issue, message: labels[issue][0] }
    if (!base.issue && mandatory && publish) base.issue = { code: publish, message: labels[publish][0] }
    const requiresCompany = access.scope === 'company' || courseJsonRequiresCompany(data)
    if (!base.issue && (!requiresCompany || rowCompanyId)) inputs.set(entry.key, entry)
    const canSynthesizeOffer = Boolean(
      access.scope === 'staff' && access.offers && !offer && run && rowCompanyId,
    )
    const synthesizeBlocked =
      canSynthesizeOffer && run && (courseJsonNeedsMeeting(run) || !runHasFutureStart(run))
    const selectedAssignee = assigneeOverrides?.[entry.key] ?? null
    const effectiveAssigneeName = selectedAssignee?.display_name ?? offer?.assignee?.display_name
    const canDirectStaffOffer =
      access.scope === 'staff' &&
      access.offers &&
      !base.issue &&
      !publish &&
      (Boolean(offer) || (canSynthesizeOffer && !synthesizeBlocked))
    return {
      ...base,
      period: schedule(entry),
      requiresCompany,
      hasRun: Boolean(run),
      offer: !!offer,
      canSynthesizeOffer,
      canPublish: canDirectStaffOffer && !mandatory,
      canAssign: canDirectStaffOffer,
      sourceCompany: data.organisation_name ?? null,
      companyId: rowCompanyId,
      companyName: targetCompany?.name ?? null,
      companyMismatch,
      person: offer?.assignee?.display_name,
      selectedAssignee,
      effectiveAssigneeName,
      topicNames: [
        ...new Set([...(course.topics ?? []), ...(offer?.topics ?? [])].map((item) => item.label_de)),
      ],
      attachments: (materials ?? []).filter((m) => !isCourseJsonPdfMaterial(m)).map((m) => m.name),
      skippedPdfs: (materials ?? []).filter((m) => isCourseJsonPdfMaterial(m)).map((m) => m.name),
      requiredAssignment: mandatory,
      publishHint: publish ? labels[publish][0] : undefined,
      amount: quote && 'total' in quote ? formatCurrencyDe(quote.total, quote.currency) : undefined,
    }
  })
  const groups = Array.from(inputs.values(), (entry) => ({
    key: entry.key,
    candidates: courseJsonMatchCandidates(
      entry.key,
      entry.packageData,
      resolveRowCompany(entry.key, companyOverrides, company),
    ),
  }))
  const parallel = new Map<string, string>()
  for (const [first, ...rest] of courseJsonParallelGroups(groups))
    if (first) for (const key of rest) parallel.set(key, first)
  for (const row of rows) row.parallel = parallel.get(row.key)
  return { rows, inputs, groups }
}
export function matchReview(
  review: ReturnType<typeof localReview>,
  results: Record<string, CourseJsonExistingMatch[]>,
) {
  const related = new Map(
    review.groups.map((g) => [g.key, g.candidates.flatMap((c) => results[c.key] ?? [])]),
  )
  return review.rows.map((row) => ({
    ...row,
    matches: related.get(row.key) ?? [],
  }))
}
export function reviewedAction(
  row: ReviewRow,
  entry: CourseJsonBatchReadyEntry,
  company: string | null,
  scope: ExchangeScope,
  action: 'draft' | 'publish' | 'assign',
  copy: boolean,
  assignee?: ExchangeAssignee | null,
): CourseJsonBatchSelection {
  if (row.issue || row.key !== entry.key || (row.requiresCompany && !company))
    throw new Error('course_json_batch_destination')
  if (!!(row.matches.length || row.parallel) !== copy) throw new Error('course_json_existing_match')
  const synthesizeOffer = scope === 'staff' && !entry.packageData.offer && action !== 'draft'
  if (synthesizeOffer && (!entry.packageData.run || !company || !row.canSynthesizeOffer))
    throw new Error('course_json_offer_required')
  const hasOffer = Boolean(entry.packageData.offer) || synthesizeOffer
  const publish = hasOffer && action !== 'draft'
  const assign = publish && action === 'assign'
  const chosenAssignee = assign ? (assignee ?? row.selectedAssignee ?? null) : null
  const assigneeName =
    chosenAssignee?.display_name ?? (assign ? entry.packageData.offer?.assignee?.display_name : undefined)
  if (
    (publish && (scope === 'company' || row.publishHint)) ||
    (synthesizeOffer && !row.canPublish && !row.canAssign) ||
    (row.requiredAssignment && !assign) ||
    (assign && !assigneeName)
  )
    throw new Error('course_json_publication_incomplete')
  return {
    entry,
    organisationId: company,
    publish,
    assign,
    createCopy: copy,
    ...(synthesizeOffer ? { synthesizeOffer: true } : {}),
    ...(chosenAssignee ? { assignee: chosenAssignee } : {}),
    ...(row.parallel ? { parallelBaseKey: row.parallel } : {}),
  }
}

export function formatBytes(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1).replace('.', ',')} KiB`
  return `${(bytes / (1024 * 1024)).toFixed(2).replace('.', ',')} MiB`
}

function formatDurationMinutes(minutes: number): string {
  const whole = Math.max(0, Math.round(minutes))
  const h = Math.floor(whole / 60)
  const m = whole % 60
  if (h && m) return `${h} Std. ${m} Min.`
  if (h) return `${h} Std.`
  return `${m} Min.`
}

function formatCurrency(value: number, currency: string): string {
  return formatCurrencyDe(value, currency)
}

const rateUnitLabels: Record<string, string> = {
  per_day: 'Pro Tag',
  per_hour: 'Pro Stunde',
  per_teaching_unit: 'Pro Unterrichtseinheit',
  fixed_total: 'Pauschal',
}

const audienceLabels: Record<string, string> = {
  staff: 'Lehrteam',
  client: 'Unternehmen',
  participants: 'Teilnehmende',
  all: 'Alle Kursrollen',
  job_before: 'Vor verbindlicher Zuweisung',
  job_after: 'Nach verbindlicher Zuweisung',
}

const categoryLabels: Record<string, string> = {
  material: 'Kursmaterial',
  report: 'Bericht',
}

const deliveryModeLabels: Record<string, string> = {
  online: 'Online',
  onsite: 'Vor Ort',
  hybrid: 'Hybrid',
}

const meetingPlatformLabels: Record<string, string> = {
  teams: 'Microsoft Teams',
  zoom: 'Zoom',
  meet: 'Google Meet',
  webex: 'Webex',
  other: 'Andere Plattform',
}

export function buildExchangePreview(
  data: CourseJsonPackage,
  row: ReviewRow,
  action: string,
  targetCompanyName: string | null,
  selectedAssignee: ExchangeAssignee | null,
) {
  const { course, run, offer, materials = [] } = data
  const sessionFormat = run
    ? getDateTimeFormatter('de-DE', {
        dateStyle: 'medium',
        timeStyle: 'short',
        timeZone: run.time_zone,
      })
    : null
  const sessions = (run?.sessions ?? []).map((s, index) => {
    const startMs = Date.parse(s.starts_at)
    const endMs = Date.parse(s.ends_at)
    const durationMinutes = Number.isFinite(startMs) && Number.isFinite(endMs) ? (endMs - startMs) / 60000 : 0
    return {
      index: index + 1,
      rangeLabel: sessionFormat ? sessionFormat.formatRange(startMs, endMs) : `${s.starts_at} – ${s.ends_at}`,
      startsAtIso: s.starts_at,
      endsAtIso: s.ends_at,
      durationMinutes,
      durationLabel: formatDurationMinutes(durationMinutes),
    }
  })
  const totalDurationMinutes = sessions.reduce((sum, s) => sum + s.durationMinutes, 0)
  const overrides = (run?.delivery?.overrides ?? []).map((o) => {
    const startMs = Date.parse(o.starts_at)
    const endMs = Date.parse(o.ends_at)
    return {
      rangeLabel: sessionFormat ? sessionFormat.formatRange(startMs, endMs) : `${o.starts_at} – ${o.ends_at}`,
      mode: o.config.mode ? (deliveryModeLabels[o.config.mode] ?? o.config.mode) : undefined,
      venueName: o.config.venue_name ?? undefined,
      meetingPlatform: o.config.meeting_platform
        ? (meetingPlatformLabels[o.config.meeting_platform] ?? o.config.meeting_platform)
        : undefined,
    }
  })
  const quote = courseJsonOfferTotal(data)
  const pricing = offer?.pricing
  const platformShareLabel = pricing
    ? pricing.platform_percent !== undefined
      ? `${pricing.platform_percent.toFixed(2).replace('.', ',')} %`
      : pricing.platform_share_fixed_total !== undefined
        ? `${formatCurrency(pricing.platform_share_fixed_total, pricing.currency)} (pauschal)`
        : pricing.platform_share_per_teaching_day !== undefined
          ? `${formatCurrency(pricing.platform_share_per_teaching_day, pricing.currency)} / Unterrichtstag`
          : 'Nicht angegeben'
    : undefined
  const formattedMaterials = materials.map((m) => ({
    name: m.name,
    audience: audienceLabels[m.audience] ?? m.audience,
    category: categoryLabels[m.category] ?? m.category,
    mimeType: m.mime_type,
    sizeBytes: m.size_bytes,
    sizeLabel: formatBytes(m.size_bytes),
    skippedPdf: isCourseJsonPdfMaterial(m),
  }))
  const willSynthesizeOffer = Boolean(!offer && run && (action === 'publish' || action === 'assign'))
  const deadlineLabel = offer?.claim_deadline
    ? formatDateTimeDe(Date.parse(offer.claim_deadline), run?.time_zone)
    : undefined

  return {
    fileName: row.name,
    courseTitle: course.title,
    kindLabel: !run
      ? 'Kursvorlage'
      : offer
        ? offer.linked_course
          ? 'Kurs mit verknüpftem Auftrag'
          : 'Eigenständige Ausschreibung'
        : willSynthesizeOffer
          ? 'Kursdurchführung (Auftrag wird erzeugt)'
          : 'Kursdurchführung',
    sourceCompany: data.organisation_name ?? null,
    targetCompany: targetCompanyName,
    companyMismatch: Boolean(row.companyMismatch),
    description: course.description?.trim() || null,
    syllabus: course.syllabus?.trim() || null,
    prerequisites: course.prerequisites?.trim() || null,
    examRequired: Boolean(run?.exam_required ?? course.exam_required),
    courseExamRequired: course.exam_required,
    runExamRequired: run?.exam_required,
    teachingLanguage:
      run?.teaching_language === 'de'
        ? 'Deutsch'
        : run?.teaching_language === 'en'
          ? 'Englisch'
          : 'Nicht angegeben',
    courseTopics: course.topics ?? [],
    planningBudget: course.planning_budget
      ? {
          amountLabel: formatCurrency(course.planning_budget.amount, course.planning_budget.currency),
          rateUnitLabel: course.planning_budget.rate_unit
            ? (rateUnitLabels[course.planning_budget.rate_unit] ?? course.planning_budget.rate_unit)
            : 'Nicht angegeben',
        }
      : null,
    delivery: run
      ? {
          timeZone: run.time_zone,
          deliveryType: deliveryModeLabels[run.delivery_type] ?? run.delivery_type,
          venue: run.venue?.trim() || null,
          defaultMode: run.delivery?.defaults.mode
            ? (deliveryModeLabels[run.delivery.defaults.mode] ?? run.delivery.defaults.mode)
            : null,
          defaultVenueName: run.delivery?.defaults.venue_name ?? null,
          defaultMeetingPlatform: run.delivery?.defaults.meeting_platform
            ? (meetingPlatformLabels[run.delivery.defaults.meeting_platform] ??
              run.delivery.defaults.meeting_platform)
            : null,
          needsMeetingLink: courseJsonNeedsMeeting(run),
          overridesEnabled: Boolean(run.delivery?.overrides_enabled),
          overrides,
        }
      : null,
    sessions,
    totalDurationLabel: formatDurationMinutes(totalDurationMinutes),
    offer: offer
      ? {
          synthesized: false,
          title: offer.title ?? course.title,
          description: offer.description?.trim() || null,
          linkedCourse: offer.linked_course,
          location: offer.location?.trim() || null,
          audience: offer.audience === 'company' ? 'Nur eigene Dozierende' : 'Stellenbörse',
          publication:
            offer.publication === 'published'
              ? 'Veröffentlicht'
              : offer.publication === 'recorded'
                ? 'Bestandsauftrag'
                : 'Entwurf',
          terms: offer.terms?.trim() || null,
          claimDeadline: deadlineLabel ?? null,
          requiresContract: Boolean(offer.requires_contract),
          topics: offer.topics ?? [],
          internalCustomerPriceLabel:
            offer.internal_customer_price !== undefined
              ? formatCurrency(offer.internal_customer_price, 'EUR')
              : null,
          pricing: pricing
            ? {
                basisLabel: pricing.basis === 'gross' ? 'Brutto (Auftragspreis)' : 'Netto (Honorar)',
                amountLabel: formatCurrency(pricing.amount, pricing.currency),
                totalAmountLabel:
                  quote && 'total' in quote
                    ? `${formatCurrency(quote.total, quote.currency)}${quote.derived ? ' (aus Terminen berechnet)' : ''}`
                    : quote && 'issue' in quote
                      ? labels[quote.issue][0]
                      : 'Nicht angegeben',
                currency: pricing.currency,
                rateUnitLabel: rateUnitLabels[pricing.rate_unit] ?? pricing.rate_unit,
                platformShareLabel: platformShareLabel ?? 'Nicht angegeben',
              }
            : null,
          trainingComponents: offer.training_components
            ? {
                unitMinutes: offer.training_components.configuration.unit_minutes,
                unpaidBreakCount: offer.training_components.unpaid_breaks.length,
                physicalSessionCount: offer.training_components.physical_sessions.length,
                items: offer.training_components.configuration.components.map((c) => ({
                  kind: c.kind,
                  basis: c.basis,
                  treatment: c.treatment,
                  customerRate: c.customer_rate,
                  agreedRate: c.agreed_rate ?? null,
                  quantity: c.quantity ?? null,
                  reason: c.reason || null,
                  sessionRateCount: c.session_rates?.length ?? 0,
                })),
              }
            : null,
        }
      : willSynthesizeOffer
        ? {
            synthesized: true,
            title: course.title,
            description: null,
            linkedCourse: true,
            location: null,
            audience: 'Nur eigene Dozierende',
            publication: 'Veröffentlicht',
            terms: defaultSynthesizedOfferTerms,
            claimDeadline: null,
            requiresContract: false,
            topics: [],
            internalCustomerPriceLabel: null,
            pricing: null,
            trainingComponents: null,
          }
        : null,
    fileAssignee: offer?.assignee
      ? {
          displayName: offer.assignee.display_name,
          accountId: offer.assignee.account_id ?? null,
        }
      : null,
    selectedAssignee: selectedAssignee
      ? {
          displayName: selectedAssignee.display_name,
          accountId: selectedAssignee.id,
        }
      : null,
    attachments: formattedMaterials.filter((m) => !m.skippedPdf),
    skippedPdfs: formattedMaterials.filter((m) => m.skippedPdf),
    matches: row.matches,
    parallel: row.parallel ?? null,
  }
}

export type ExchangePreviewData = ReturnType<typeof buildExchangePreview>
