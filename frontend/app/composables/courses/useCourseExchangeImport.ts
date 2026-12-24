import { computed, onScopeDispose, ref, shallowRef, watch, type ComputedRef } from 'vue'
import {
  importReviewed,
  listLecturerCandidates,
  listMarketplaceLecturerCandidates,
  reviewDestination,
  type ExchangeContext,
  type ExchangeLecturerCandidate,
} from '~/lib/course-exchange'
import { exchangeError, type ExchangeDiagnostic } from '~/lib/exchange-errors'
import type { ReviewEntry } from '~/lib/exchange-inspect'
import { inspectInBrowser } from '~/lib/exchange-reader'
import {
  buildExchangePreview,
  localReview,
  matchReview,
  matchUnambiguousCompanyId,
  NO_COMPANY_VALUE,
  resolveRowCompany,
  reviewedAction,
  type Access,
  type ExchangeAction,
  type ExchangeAssignee,
  type ExchangeAudience,
  type ExchangeMeetingDraft,
  type RowState,
} from '~/lib/exchange-review'
import { invalidateDomainQueries } from '~/lib/query-client'
import {
  applyCourseJsonBatch,
  createCourseJsonBatchPlan,
  type CourseJsonBatchAttempt,
} from '../../../shared/courses/course-json-batch'
import type { CourseJsonExistingMatch } from '../../../shared/courses/course-json-batch-existing'

const CHECK_DEBOUNCE_MS = 250
const LECTURER_SEARCH_DEBOUNCE_MS = 250

export interface CourseExchangeImportOptions {
  access: ComputedRef<Access>
  initialCompany: ComputedRef<string>
  makeContext: (signal?: AbortSignal) => ExchangeContext
}

/** Manages browser inspection, matching, planning, lecturer lookup, and batch import execution for course JSON packages. */
export function useCourseExchangeImport(opts: CourseExchangeImportOptions) {
  const busy = ref<'read' | 'check' | 'import' | ''>('')
  const issue = shallowRef<ExchangeDiagnostic>()
  const entries = shallowRef<ReviewEntry[]>([])
  const matches = shallowRef<Record<string, CourseJsonExistingMatch[]> | null>(null)
  const company = ref(opts.initialCompany.value)
  const companies = shallowRef<Record<string, string>>({})
  const actions = shallowRef<Record<string, string>>({})
  const copies = shallowRef<Record<string, boolean>>({})
  const assignees = shallowRef<Record<string, ExchangeAssignee | null>>({})
  const audiences = shallowRef<Record<string, ExchangeAudience>>({})
  const requiresContracts = shallowRef<Record<string, boolean>>({})
  const meetingLinks = shallowRef<Record<string, ExchangeMeetingDraft>>({})
  const bulkAction = ref<ExchangeAction>('draft')
  const bulkAssignee = shallowRef<ExchangeAssignee | null>(null)
  const bulkAudience = ref<ExchangeAudience>('company')
  const bulkRequiresContract = ref(false)
  const bulkCompany = ref('')
  const bulkFeedback = ref('')
  const lecturerSearch = ref('')
  const lecturerRosterOnly = ref(false)
  const lecturers = shallowRef<ExchangeLecturerCandidate[]>([])
  const lecturersByCompany = shallowRef<Record<string, ExchangeLecturerCandidate[]>>({})
  const lecturersBusy = ref(false)
  const lecturersLoaded = ref(false)
  const lecturersIssue = shallowRef<ExchangeDiagnostic>()
  const previewKey = ref<string | null>(null)
  const plan = shallowRef<CourseJsonBatchAttempt[]>([])
  const outcomes = shallowRef<Record<string, RowState>>({})
  const approved = ref(false)

  let active: AbortController | undefined
  let lecturerActive: AbortController | undefined
  let checkTimer: ReturnType<typeof setTimeout> | undefined
  let lecturerTimer: ReturnType<typeof setTimeout> | undefined
  let lastCheckedCompanyKey = ''
  let lastCheckedRowCompanies = new Map<string, string | null>()

  const review = computed(() =>
    localReview(entries.value, opts.access.value, company.value || null, companies.value, assignees.value, {
      audiences: audiences.value,
      requiresContracts: requiresContracts.value,
      meetingLinks: meetingLinks.value,
    }),
  )
  const enabledKeys = computed(() => new Set(review.value.inputs.keys()))
  const rows = computed(() => matchReview(review.value, matches.value ?? {}))
  const locked = computed(() => !!busy.value || plan.value.length > 0)
  const complete = computed(
    () => Object.values(outcomes.value).filter((item) => item.status === 'imported').length,
  )
  const selected = computed(() =>
    rows.value.filter(
      (row) =>
        outcomes.value[row.key]?.status !== 'imported' &&
        actions.value[row.key] &&
        actions.value[row.key] !== 'skip' &&
        ((!row.matches.length && !row.parallel) || copies.value[row.key]),
    ),
  )
  const commitCount = computed(() =>
    plan.value.length ? plan.value.length - complete.value : selected.value.length,
  )
  const committing = computed(
    () =>
      selected.value.some(
        (row) => actions.value[row.key] !== 'draft' && actions.value[row.key] !== 'template',
      ) ||
      (opts.access.value.scope === 'company' && selected.value.some((row) => row.offer)),
  )
  const previewData = computed(() => {
    if (previewKey.value === null) return null
    const entry = entries.value.find((item) => item.key === previewKey.value)
    const row = rows.value.find((item) => item.key === previewKey.value)
    if (!entry || entry.status === 'invalid' || !row) return null
    const rowCompanyId = resolveRowCompany(row.key, companies.value, company.value)
    const targetName = rowCompanyId
      ? (opts.access.value.companies.find((c) => c.id === rowCompanyId)?.name ?? null)
      : null
    return buildExchangePreview(
      entry.packageData,
      row,
      actions.value[row.key] ?? 'skip',
      targetName,
      assignees.value[row.key] ?? null,
    )
  })

  function companySignature() {
    const overrides = Object.entries(companies.value)
      .sort(([a], [b]) => a.localeCompare(b))
      .map(([key, value]) => `${key}=${value}`)
      .join('|')
    return `${company.value}::${overrides}`
  }

  function clearCheckTimer() {
    if (checkTimer !== undefined) {
      clearTimeout(checkTimer)
      checkTimer = undefined
    }
  }

  function clearLecturerTimer() {
    if (lecturerTimer !== undefined) {
      clearTimeout(lecturerTimer)
      lecturerTimer = undefined
    }
  }

  function scheduleCheck() {
    clearCheckTimer()
    checkTimer = setTimeout(() => {
      checkTimer = undefined
      if (entries.value.length && !locked.value) void check()
    }, CHECK_DEBOUNCE_MS)
  }

  function reset() {
    clearCheckTimer()
    clearLecturerTimer()
    active?.abort()
    lecturerActive?.abort()
    entries.value = []
    matches.value = null
    companies.value = {}
    actions.value = {}
    copies.value = {}
    assignees.value = {}
    audiences.value = {}
    requiresContracts.value = {}
    meetingLinks.value = {}
    bulkAssignee.value = null
    bulkAudience.value = 'company'
    bulkRequiresContract.value = false
    bulkCompany.value = ''
    bulkFeedback.value = ''
    lecturersByCompany.value = {}
    lecturersIssue.value = undefined
    lecturersBusy.value = false
    previewKey.value = null
    outcomes.value = {}
    plan.value = []
    approved.value = false
    issue.value = undefined
    busy.value = ''
    lastCheckedCompanyKey = ''
    lastCheckedRowCompanies = new Map()
  }

  function start(name: 'check' | 'read' | 'import') {
    clearCheckTimer()
    active?.abort()
    active = new AbortController()
    issue.value = undefined
    busy.value = name
    return active.signal
  }

  watch(opts.access, () => {
    reset()
    company.value = opts.initialCompany.value
    lecturers.value = []
    lecturersByCompany.value = {}
    lecturersLoaded.value = false
  })
  watch([actions, copies, assignees, audiences, requiresContracts, meetingLinks], () => {
    approved.value = false
  })
  watch([company, companies], () => {
    if (!entries.value.length || locked.value) return
    if (companySignature() === lastCheckedCompanyKey) return
    scheduleCheck()
  })
  watch([lecturerSearch, lecturerRosterOnly], () => {
    if (opts.access.value.scope !== 'staff' || !opts.access.value.offers) return
    if (!lecturersLoaded.value && !lecturerSearch.value.trim()) return
    clearLecturerTimer()
    lecturerTimer = setTimeout(() => {
      lecturerTimer = undefined
      void searchLecturers()
    }, LECTURER_SEARCH_DEBOUNCE_MS)
  })
  onScopeDispose(() => {
    clearCheckTimer()
    clearLecturerTimer()
    active?.abort()
    lecturerActive?.abort()
  })

  function clearFailedOutcome(key: string) {
    if (outcomes.value[key]?.status === 'failed') {
      const next = { ...outcomes.value }
      delete next[key]
      outcomes.value = next
    }
  }

  function setAction(key: string, value: string) {
    if (outcomes.value[key]?.status === 'imported') return
    actions.value = { ...actions.value, [key]: value }
    clearFailedOutcome(key)
    bulkFeedback.value = ''
  }

  function setCopy(key: string, value: boolean) {
    if (outcomes.value[key]?.status === 'imported') return
    copies.value = { ...copies.value, [key]: value }
    clearFailedOutcome(key)
  }

  function setRowCompany(key: string, value: string) {
    if (outcomes.value[key]?.status === 'imported') return
    const next = { ...companies.value }
    if (!value) delete next[key]
    else next[key] = value
    companies.value = next
    clearFailedOutcome(key)
    bulkFeedback.value = ''
  }

  function setRowAssignee(key: string, value: ExchangeAssignee | null) {
    if (outcomes.value[key]?.status === 'imported') return
    assignees.value = { ...assignees.value, [key]: value }
    clearFailedOutcome(key)
    bulkFeedback.value = ''
    if (!value && actions.value[key] === 'assign') {
      const row = rows.value.find((item) => item.key === key)
      if (!row?.person) {
        actions.value = { ...actions.value, [key]: row?.requiredAssignment ? 'skip' : 'draft' }
      }
    }
  }

  function setRowAudience(key: string, value: ExchangeAudience) {
    if (outcomes.value[key]?.status === 'imported') return
    audiences.value = { ...audiences.value, [key]: value }
    if (value === 'company' && Object.hasOwn(requiresContracts.value, key)) {
      const nextContracts = { ...requiresContracts.value }
      delete nextContracts[key]
      requiresContracts.value = nextContracts
    }
    const updatedRow = rows.value.find((item) => item.key === key)
    if (
      updatedRow &&
      (actions.value[key] === 'publish' || actions.value[key] === 'assign') &&
      value === 'marketplace' &&
      !updatedRow.hasPricing
    ) {
      actions.value = { ...actions.value, [key]: 'draft' }
    }
    clearFailedOutcome(key)
    bulkFeedback.value = ''
  }

  function setRowRequiresContract(key: string, value: boolean) {
    if (outcomes.value[key]?.status === 'imported') return
    requiresContracts.value = { ...requiresContracts.value, [key]: value }
    clearFailedOutcome(key)
    bulkFeedback.value = ''
  }

  function setRowMeetingLink(key: string, value: ExchangeMeetingDraft) {
    if (outcomes.value[key]?.status === 'imported') return
    meetingLinks.value = { ...meetingLinks.value, [key]: value }
    clearFailedOutcome(key)
    bulkFeedback.value = ''
  }

  async function applyCompanyToAll() {
    if (locked.value || !entries.value.length) return
    if (opts.access.value.scope === 'company' && !company.value) return
    if (company.value) {
      const next: Record<string, string> = {}
      for (const entry of entries.value) {
        if (entry.status === 'ready') next[entry.key] = company.value
      }
      companies.value = next
    } else {
      companies.value = {}
    }
    bulkFeedback.value = ''
    await check()
  }

  async function applyCompanyToTargets(targetCompanyId: string, targetKeys?: ReadonlySet<string>) {
    if (locked.value || !entries.value.length) return
    if (opts.access.value.scope === 'company' && (!targetCompanyId || targetCompanyId === NO_COMPANY_VALUE))
      return
    const next = { ...companies.value }
    let applied = 0
    for (const entry of entries.value) {
      if (entry.status !== 'ready' || outcomes.value[entry.key]?.status === 'imported') continue
      if (targetKeys && targetKeys.size > 0 && !targetKeys.has(entry.key)) continue
      if (!targetCompanyId) delete next[entry.key]
      else next[entry.key] = targetCompanyId
      applied++
    }
    companies.value = next
    bulkFeedback.value =
      applied === 1
        ? 'Unternehmen für 1 Kurs aktualisiert.'
        : `Unternehmen für ${applied} Kurse aktualisiert.`
    await check()
  }

  function applyCopyToDuplicates(copyFlag: boolean, targetKeys?: ReadonlySet<string>) {
    if (locked.value) return { applied: 0 }
    const next = { ...copies.value }
    let applied = 0
    for (const row of rows.value) {
      if (targetKeys && targetKeys.size > 0 && !targetKeys.has(row.key)) continue
      if (outcomes.value[row.key]?.status === 'imported' || !enabledKeys.value.has(row.key)) continue
      if (!row.matches.length && !row.parallel) continue
      next[row.key] = copyFlag
      applied++
    }
    copies.value = next
    approved.value = false
    bulkFeedback.value =
      applied === 0
        ? 'Keine Duplikate in der Auswahl gefunden.'
        : copyFlag
          ? `${applied} ${applied === 1 ? 'Duplikat' : 'Duplikate'} als Kopie markiert.`
          : `Kopien-Markierung für ${applied} ${applied === 1 ? 'Duplikat' : 'Duplikate'} entfernt.`
    return { applied }
  }

  function applyBulkAudience(
    audience: ExchangeAudience = bulkAudience.value,
    requiresContract: boolean = bulkRequiresContract.value,
    targetKeys?: ReadonlySet<string>,
  ) {
    if (locked.value) return { applied: 0, skipped: 0 }
    const nextAudiences = { ...audiences.value }
    const nextContracts = { ...requiresContracts.value }
    const nextActions = { ...actions.value }
    let applied = 0
    let skipped = 0
    for (const row of rows.value) {
      if (targetKeys && targetKeys.size > 0 && !targetKeys.has(row.key)) continue
      if (outcomes.value[row.key]?.status === 'imported' || !enabledKeys.value.has(row.key)) {
        skipped++
        continue
      }
      if (!row.canChangeAudience || (audience === 'marketplace' && !row.hasPricing)) {
        skipped++
        continue
      }
      nextAudiences[row.key] = audience
      if (audience === 'marketplace') nextContracts[row.key] = requiresContract
      else delete nextContracts[row.key]
      if (
        audience === 'marketplace' &&
        !row.hasPricing &&
        (nextActions[row.key] === 'publish' || nextActions[row.key] === 'assign')
      ) {
        nextActions[row.key] = 'draft'
      }
      applied++
    }
    audiences.value = nextAudiences
    requiresContracts.value = nextContracts
    actions.value = nextActions
    approved.value = false
    bulkFeedback.value = `${applied} ${applied === 1 ? 'Kurs' : 'Kurse'} auf ${audience === 'company' ? 'Unternehmens-Pool' : 'Stellenbörse'} gesetzt${skipped ? ` · ${skipped} nicht passend` : ''}.`
    return { applied, skipped }
  }

  function applyBulkAssignee(targetKeys?: ReadonlySet<string>) {
    if (locked.value || !bulkAssignee.value) return
    const next = { ...assignees.value }
    let applied = 0
    for (const row of rows.value) {
      if (targetKeys && targetKeys.size > 0 && !targetKeys.has(row.key)) continue
      if (outcomes.value[row.key]?.status === 'imported') continue
      if (!enabledKeys.value.has(row.key) || !row.canAssign) continue
      next[row.key] = bulkAssignee.value
      applied++
    }
    assignees.value = next
    bulkFeedback.value =
      applied === 0
        ? 'Keine passenden Kurse für die Dozentenzuweisung.'
        : applied === 1
          ? `1 Kurs auf ${bulkAssignee.value.display_name} gesetzt.`
          : `${applied} Kurse auf ${bulkAssignee.value.display_name} gesetzt.`
  }

  function applyBulkAction(
    targetAction: ExchangeAction = bulkAction.value,
    targetKeys?: ReadonlySet<string>,
  ) {
    if (locked.value) return { applied: 0, skipped: 0 }
    const nextActions = { ...actions.value }
    const nextAssignees = { ...assignees.value }
    let applied = 0
    let skipped = 0
    for (const row of rows.value) {
      if (targetKeys && targetKeys.size > 0 && !targetKeys.has(row.key)) continue
      if (outcomes.value[row.key]?.status === 'imported') continue
      if (!enabledKeys.value.has(row.key)) {
        skipped++
        continue
      }
      if (targetAction === 'skip') {
        nextActions[row.key] = 'skip'
        applied++
      } else if (targetAction === 'template') {
        if (row.requiredAssignment) {
          skipped++
        } else {
          nextActions[row.key] = 'template'
          applied++
        }
      } else if (targetAction === 'draft') {
        if (row.requiredAssignment || !row.hasRun) {
          skipped++
        } else {
          nextActions[row.key] = 'draft'
          applied++
        }
      } else if (targetAction === 'publish') {
        if (row.canPublish) {
          nextActions[row.key] = 'publish'
          applied++
        } else {
          skipped++
        }
      } else if (targetAction === 'assign') {
        if (!row.canAssign) {
          skipped++
          continue
        }
        const currentOverride = nextAssignees[row.key] ?? null
        const effectiveName = currentOverride?.display_name ?? row.person ?? bulkAssignee.value?.display_name
        if (!effectiveName) {
          skipped++
          continue
        }
        if (!currentOverride && !row.person && bulkAssignee.value) {
          nextActions[row.key] = 'assign'
          nextAssignees[row.key] = bulkAssignee.value
          applied++
          continue
        }
        nextActions[row.key] = 'assign'
        applied++
      }
    }
    assignees.value = nextAssignees
    actions.value = nextActions
    approved.value = false
    bulkFeedback.value = `${applied} ${applied === 1 ? 'Kurs' : 'Kurse'} aktualisiert${skipped ? ` · ${skipped} nicht passend` : ''}.`
    return { applied, skipped }
  }

  async function searchLecturers(query?: string) {
    if (opts.access.value.scope !== 'staff' || !opts.access.value.offers) return
    if (query !== undefined) lecturerSearch.value = query
    lecturerActive?.abort()
    lecturerActive = new AbortController()
    const signal = lecturerActive.signal
    lecturersBusy.value = true
    lecturersIssue.value = undefined
    const targetIds = Array.from(
      new Set([
        ...(company.value ? [company.value] : []),
        ...entries.value
          .filter((entry) => entry.status === 'ready')
          .map((entry) => resolveRowCompany(entry.key, companies.value, company.value))
          .filter((id): id is string => Boolean(id)),
      ]),
    )
    try {
      const ctx = opts.makeContext(signal)
      if (lecturerRosterOnly.value && targetIds.length) {
        // Query each company individually to avoid backend multi-company intersection filtering.
        const pairs = await Promise.all(
          targetIds.map(async (orgId) => {
            const list = await listLecturerCandidates(ctx, {
              rosterOrganisationIds: [orgId],
              marketplaceOrganisationIds: [orgId],
              search: lecturerSearch.value,
              limit: 30,
            })
            return [orgId, list] as const
          }),
        )
        if (signal.aborted) return
        const byCompany: Record<string, ExchangeLecturerCandidate[]> = {}
        const merged = new Map<string, ExchangeLecturerCandidate>()
        for (const [orgId, list] of pairs) {
          byCompany[orgId] = list
          for (const person of list) {
            if (!merged.has(person.id)) merged.set(person.id, person)
          }
        }
        lecturersByCompany.value = byCompany
        lecturers.value = [...merged.values()].sort(
          (a, b) => a.display_name.localeCompare(b.display_name, 'de') || a.id.localeCompare(b.id),
        )
      } else {
        const list = await listMarketplaceLecturerCandidates(ctx, {
          organisationIds: targetIds,
          search: lecturerSearch.value,
          limit: 30,
        })
        if (signal.aborted) return
        lecturersByCompany.value = {}
        lecturers.value = list
      }
      lecturersLoaded.value = true
    } catch (e) {
      if (!signal.aborted) lecturersIssue.value = exchangeError(e, 'check')
    } finally {
      if (!signal.aborted) lecturersBusy.value = false
    }
  }

  function openPreview(key: string) {
    previewKey.value = key
  }

  function closePreview() {
    previewKey.value = null
  }

  async function inspect(files: File[]) {
    if (locked.value) return
    reset()
    const signal = start('read')
    const ctx = opts.makeContext(signal)
    try {
      const result = await inspectInBrowser(files, ctx.signal)
      ctx.signal.throwIfAborted()
      if ('failure' in result) {
        issue.value = result.failure
        return
      }
      entries.value = result.entries
      const nextCompanies: Record<string, string> = {}
      const named = new Set<string>()
      for (const entry of result.entries) {
        if (entry.status !== 'ready' || !entry.packageData.organisation_name) continue
        named.add(entry.packageData.organisation_name.trim().toLocaleLowerCase('de'))
        const matchId = matchUnambiguousCompanyId(
          entry.packageData.organisation_name,
          opts.access.value.companies,
        )
        if (matchId) nextCompanies[entry.key] = matchId
      }
      companies.value = nextCompanies
      // Only preselect an unambiguous global exact match. Always show it before saving.
      const candidates = opts.access.value.companies.filter((c) =>
        named.has(c.name.trim().toLocaleLowerCase('de')),
      )
      if (!company.value && named.size === 1 && candidates.length === 1) company.value = candidates[0]!.id
    } catch (e) {
      if (!ctx.signal.aborted) issue.value = exchangeError(e, 'read')
    } finally {
      if (!ctx.signal.aborted) busy.value = ''
    }
    if (entries.value.length && !ctx.signal.aborted) await check()
  }

  async function check() {
    if (locked.value) return
    lastCheckedCompanyKey = companySignature()
    const signal = start('check')
    const ctx = opts.makeContext(signal)
    const prevActions = { ...actions.value }
    const prevCopies = { ...copies.value }
    const prevRowCompanies = lastCheckedRowCompanies
    const snapshot = review.value
    const nextRowCompanies = new Map<string, string | null>()
    for (const row of snapshot.rows) {
      nextRowCompanies.set(row.key, resolveRowCompany(row.key, companies.value, company.value))
    }
    approved.value = false
    let hasAssignable = false
    try {
      const result = await reviewDestination(
        ctx,
        snapshot.groups.flatMap((g) => g.candidates),
      )
      ctx.signal.throwIfAborted()
      matches.value = result
      const nextActions: Record<string, string> = {}
      const nextCopies: Record<string, boolean> = {}
      for (const row of matchReview(snapshot, result)) {
        const isImported = outcomes.value[row.key]?.status === 'imported'
        const prevCompany = prevRowCompanies.get(row.key)
        const nextCompany = nextRowCompanies.get(row.key) ?? null
        const isEnabled = snapshot.inputs.has(row.key)
        if (isEnabled && !isImported && row.canAssign) hasAssignable = true
        const companyUnchanged = prevRowCompanies.has(row.key) && prevCompany === nextCompany
        const prevAction = prevActions[row.key]
        const prevActionValid =
          prevAction === 'skip' ||
          (prevAction === 'template' && !row.requiredAssignment) ||
          (prevAction === 'draft' && !row.requiredAssignment && Boolean(row.hasRun)) ||
          (prevAction === 'publish' && Boolean(row.canPublish)) ||
          (prevAction === 'assign' && Boolean(row.canAssign && (row.effectiveAssigneeName || row.person)))
        if (isImported) {
          nextActions[row.key] = 'skip'
          nextCopies[row.key] = false
        } else if (companyUnchanged && isEnabled && prevAction && prevActionValid) {
          nextActions[row.key] = prevAction
          nextCopies[row.key] = row.matches.length || row.parallel ? Boolean(prevCopies[row.key]) : false
        } else {
          nextActions[row.key] =
            !isEnabled || row.requiredAssignment || row.parallel || row.matches.length || row.companyMismatch
              ? 'skip'
              : row.hasRun
                ? 'draft'
                : 'template'
          nextCopies[row.key] = false
        }
      }
      actions.value = nextActions
      copies.value = nextCopies
      lastCheckedRowCompanies = nextRowCompanies
    } catch (e) {
      if (!ctx.signal.aborted) issue.value = exchangeError(e, 'check')
    } finally {
      if (!ctx.signal.aborted) busy.value = ''
    }
    if (
      !ctx.signal.aborted &&
      hasAssignable &&
      opts.access.value.scope === 'staff' &&
      opts.access.value.offers &&
      !lecturersLoaded.value &&
      !lecturersBusy.value
    ) {
      void searchLecturers()
    }
  }

  function setOutcome(key: string, value: RowState) {
    outcomes.value = { ...outcomes.value, [key]: value }
  }

  async function apply() {
    if (busy.value || !matches.value || !commitCount.value || (committing.value && !approved.value)) return
    const signal = start('import')
    const ctx = opts.makeContext(signal)
    const account = opts.access.value.scope
    const checked = review.value.inputs
    try {
      if (!plan.value.length) {
        const selections = selected.value.map((row) => {
          const source = checked.get(row.key)
          const action = actions.value[row.key]
          if (
            !source ||
            (action !== 'template' && action !== 'draft' && action !== 'publish' && action !== 'assign')
          )
            throw new Error('course_json_batch_destination')
          const rowCompanyId = resolveRowCompany(row.key, companies.value, company.value)
          const rowAssignee = assignees.value[row.key] ?? null
          const preparedSource =
            action === 'template'
              ? {
                  ...source,
                  packageData: {
                    ...source.packageData,
                    run: null,
                    offer: null,
                    materials: [],
                  },
                }
              : source
          const audienceOverride =
            action !== 'template' && row.canChangeAudience ? audiences.value[row.key] : undefined
          const requiresContractOverride =
            action !== 'template' && row.effectiveAudience === 'marketplace'
              ? requiresContracts.value[row.key]
              : undefined
          const selection = reviewedAction(
            row,
            preparedSource,
            rowCompanyId,
            account,
            action,
            !!copies.value[row.key],
            rowAssignee,
            {
              audienceOverride,
              requiresContractOverride,
            },
          )
          if (
            selection.parallelBaseKey !== undefined &&
            outcomes.value[selection.parallelBaseKey]?.status === 'imported'
          ) {
            const copy = { ...selection }
            delete copy.parallelBaseKey
            return copy
          }
          return selection
        })
        const prepared = await createCourseJsonBatchPlan(selections, ctx.session.user.id, account)
        ctx.signal.throwIfAborted()
        plan.value = prepared
      }
      const done = Object.entries(outcomes.value)
        .filter(([, item]) => item.status === 'imported')
        .map(([key]) => key)
      const pending = plan.value.filter((item) => !done.includes(item.key))
      for (const item of pending) setOutcome(item.key, { status: 'pending', requestId: item.requestId })
      await applyCourseJsonBatch(
        pending,
        async (attempt) => {
          ctx.signal.throwIfAborted()
          setOutcome(attempt.key, { status: 'saving', requestId: attempt.requestId })
          return importReviewed(ctx, account, attempt)
        },
        {
          signal: ctx.signal,
          importedKeys: done,
          onOutcome: (outcome) => {
            if (ctx.signal.aborted) return
            const requestId = outcomes.value[outcome.key]?.requestId
            setOutcome(
              outcome.key,
              outcome.status === 'failed'
                ? { status: 'failed', issue: exchangeError(outcome.error), requestId }
                : { status: 'imported', receipt: outcome.receipt, requestId },
            )
            if (outcome.status !== 'failed') {
              invalidateDomainQueries('course-', 'agenda', 'templates:', 'orders:', 'dashboard')
            }
          },
        },
      )
      if (!ctx.signal.aborted) {
        const hasFailed = plan.value.some((item) => outcomes.value[item.key]?.status === 'failed')
        const hasUnattempted = plan.value.some((item) => outcomes.value[item.key]?.status === 'pending')
        if (hasFailed && !hasUnattempted) {
          plan.value = []
          approved.value = false
        }
      }
    } catch (e) {
      if (!ctx.signal.aborted) issue.value = exchangeError(e)
    } finally {
      if (!ctx.signal.aborted) busy.value = ''
    }
  }

  return {
    busy,
    issue,
    entries,
    matches,
    company,
    companies,
    actions,
    copies,
    assignees,
    audiences,
    requiresContracts,
    meetingLinks,
    bulkAction,
    bulkAssignee,
    bulkAudience,
    bulkRequiresContract,
    bulkCompany,
    bulkFeedback,
    lecturerSearch,
    lecturerRosterOnly,
    lecturers,
    lecturersByCompany,
    lecturersBusy,
    lecturersLoaded,
    lecturersIssue,
    previewKey,
    previewData,
    plan,
    outcomes,
    approved,
    enabledKeys,
    rows,
    locked,
    complete,
    commitCount,
    committing,
    setAction,
    setCopy,
    setRowCompany,
    setRowAssignee,
    setRowAudience,
    setRowRequiresContract,
    setRowMeetingLink,
    applyCompanyToAll,
    applyCompanyToTargets,
    applyCopyToDuplicates,
    applyBulkAudience,
    applyBulkAssignee,
    applyBulkAction,
    searchLecturers,
    openPreview,
    closePreview,
    reset,
    inspect,
    check,
    apply,
  }
}
