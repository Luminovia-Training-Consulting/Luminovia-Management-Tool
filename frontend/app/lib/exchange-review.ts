import {
  courseJsonParallelGroups,
  type CourseJsonBatchSelection,
  type CourseJsonBatchReadyEntry,
} from '../../shared/courses/course-json-batch'
import {
  courseJsonMatchCandidates,
  getCourseJsonTimingIssue,
  type CourseJsonImportResult,
} from '../../shared/courses/course-json-import-review'
import {
  courseJsonRequiresCompany,
  companyCourseJsonRejection,
  courseJsonOfferTotal,
  courseJsonPublicationIssue,
  isCourseJsonPdfMaterial,
} from '../../shared/courses/course-json-package'
import type { CourseJsonExistingMatch } from '../../shared/courses/course-json-batch-existing'
import { labels } from '../../shared/courses/labels'
import type { ExchangeScope } from './course-exchange'
import type { ExchangeDiagnostic } from './exchange-errors'
import type { ReviewEntry } from './exchange-inspect'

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
  offer?: boolean
  person?: string
  requiredAssignment?: boolean
  matches: CourseJsonExistingMatch[]
  parallel?: string
}
function schedule(entry: CourseJsonBatchReadyEntry) {
  const { run } = entry.packageData
  if (!run?.sessions.length) return
  const starts = Math.min(...run.sessions.map((s) => Date.parse(s.starts_at)))
  const ends = Math.max(...run.sessions.map((s) => Date.parse(s.ends_at)))
  const format = new Intl.DateTimeFormat('de-DE', {
    dateStyle: 'medium',
    timeStyle: 'short',
    timeZone: run.time_zone,
  })
  return format.formatRange(starts, ends) + ' · ' + run.time_zone
}
export function localReview(entries: ReviewEntry[], access: Access, company: string | null) {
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
    }
    if (entry.status === 'invalid') return { ...base, issue: entry.diagnostic }
    const data = entry.packageData
    const { course, offer, materials } = data
    base.title = offer?.title ?? course.title
    base.description = [
      data.organisation_name,
      data.run
        ? data.run.sessions.length === 1
          ? '1 Termin'
          : data.run.sessions.length + ' Termine'
        : 'Vorlage',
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
    if (!base.issue && (!requiresCompany || company)) inputs.set(entry.key, entry)
    return {
      ...base,
      period: schedule(entry),
      requiresCompany,
      offer: !!offer,
      person: offer?.assignee?.display_name,
      topicNames: [
        ...new Set([...(course.topics ?? []), ...(offer?.topics ?? [])].map((item) => item.label_de)),
      ],
      attachments: (materials ?? []).filter((m) => !isCourseJsonPdfMaterial(m)).map((m) => m.name),
      skippedPdfs: (materials ?? []).filter((m) => isCourseJsonPdfMaterial(m)).map((m) => m.name),
      requiredAssignment: mandatory,
      publishHint: publish ? labels[publish][0] : undefined,
      amount:
        quote && 'total' in quote
          ? new Intl.NumberFormat('de-DE', {
              style: 'currency',
              currency: quote.currency,
            }).format(quote.total)
          : undefined,
    }
  })
  const groups = Array.from(inputs.values(), (entry) => ({
    key: entry.key,
    candidates: courseJsonMatchCandidates(entry.key, entry.packageData, company),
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
): CourseJsonBatchSelection {
  if (row.issue || row.key !== entry.key || (row.requiresCompany && !company))
    throw new Error('course_json_batch_destination')
  if (!!(row.matches.length || row.parallel) !== copy) throw new Error('course_json_existing_match')
  const publish = !!row.offer && action !== 'draft'
  const assign = publish && action === 'assign'
  if (
    (publish && (scope === 'company' || row.publishHint)) ||
    (row.requiredAssignment && !assign) ||
    (assign && !row.person)
  )
    throw new Error('course_json_publication_incomplete')
  return {
    entry,
    organisationId: company,
    publish,
    assign,
    createCopy: copy,
    ...(row.parallel ? { parallelBaseKey: row.parallel } : {}),
  }
}
