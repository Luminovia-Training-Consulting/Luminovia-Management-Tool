import { computed, onScopeDispose, ref, shallowRef, watch, type ComputedRef, type Ref } from 'vue'
import { abortSignalAny } from '~/lib/abort-signal'
import type { AppLocale } from '~/lib/i18n'
import {
  downloadLearningAnalyticsCsv,
  downloadLearningAnalyticsJson,
  learningAnalyticsAccessSchema,
  learningAnalyticsPreset,
  learningAnalyticsReportSchema,
  learningPeriodUntil,
  learningReportPages,
  learningReportStatus,
  learningScopeOptions,
  type AnalyticsScope,
  type LearningAnalyticsAccess,
  type LearningAnalyticsPeriod,
  type LearningAnalyticsPreset,
  type LearningAnalyticsReport,
  type LearningReportStatus,
} from '~/lib/learning-analytics'
import { scopedRpc, type RequestContext } from '~/lib/scoped-rpc'

export type LearningAnalyticsState = 'loading' | 'ready' | 'error' | 'unavailable' | 'offline'

export interface UseLearningAnalyticsOptions {
  getContext: () => RequestContext | null
  getActorKey: () => string
  fixedScope?: AnalyticsScope
  locale: Ref<AppLocale> | ComputedRef<AppLocale>
}

export function useLearningAnalytics(options: UseLearningAnalyticsOptions) {
  const access = shallowRef<LearningAnalyticsAccess>()
  const accessState = ref<LearningAnalyticsState>('loading')
  const report = shallowRef<LearningAnalyticsReport>()
  const reportState = ref<LearningAnalyticsState>('loading')

  const selectedScope = ref<AnalyticsScope>()
  const organisationId = ref('')
  const preset = ref<LearningAnalyticsPreset>('around')
  const customPeriod = shallowRef<LearningAnalyticsPeriod>()
  const status = ref<LearningReportStatus>('all')
  const searchDraft = ref('')
  const search = ref('')
  const page = ref(1)
  const dateError = ref(false)
  const exporting = ref(false)
  const exportError = ref('')

  let accessController: AbortController | undefined
  let reportController: AbortController | undefined
  let exportController: AbortController | undefined

  function isOnline(): boolean {
    return typeof navigator === 'undefined' || navigator.onLine !== false
  }

  function makeSignal(parent: AbortSignal, controller: AbortController): AbortSignal {
    return abortSignalAny([parent, controller.signal])
  }

  const scopeMeta = computed(() =>
    access.value
      ? learningScopeOptions(access.value, options.fixedScope)
      : { scopes: [] as AnalyticsScope[], defaultScope: undefined, companies: [] },
  )
  const scope = computed<AnalyticsScope | undefined>(() => {
    const candidate = selectedScope.value
    if (candidate && scopeMeta.value.scopes.includes(candidate)) return candidate
    return scopeMeta.value.defaultScope
  })
  const organisations = computed(() => {
    if (!access.value) return []
    return scope.value === 'company' ? scopeMeta.value.companies : access.value.organisations
  })
  const selectedOrganisation = computed(() => {
    const list = organisations.value
    if (scope.value === 'personal') return undefined
    const matched = list.find((entry) => entry.id === organisationId.value)
    if (matched) return matched
    return scope.value === 'company' ? list[0] : undefined
  })
  const zone = computed(() => access.value?.time_zone || 'UTC')
  const activePeriod = computed<LearningAnalyticsPeriod>(
    () => customPeriod.value ?? learningAnalyticsPreset(preset.value, new Date(), zone.value),
  )
  const companyScopeAmbiguous = computed(
    () =>
      Boolean(access.value && !access.value.staff && options.fixedScope !== 'personal') &&
      scopeMeta.value.companies.length > 1,
  )
  const hasAccess = computed(() =>
    Boolean(
      access.value && (access.value.personal || access.value.staff || scopeMeta.value.companies.length),
    ),
  )
  const activeFilterCount = computed(
    () =>
      Number(scope.value === 'staff' && Boolean(selectedOrganisation.value)) +
      Number(Boolean(customPeriod.value) || preset.value !== 'around') +
      Number(status.value !== 'all') +
      Number(Boolean(search.value)),
  )
  const lastPage = computed(() => (report.value ? learningReportPages(report.value.totals.courses) : 1))

  function abortAll() {
    accessController?.abort()
    reportController?.abort()
    exportController?.abort()
  }

  async function loadAccess() {
    accessController?.abort()
    reportController?.abort()
    exportController?.abort()
    report.value = undefined
    exportError.value = ''
    if (!isOnline()) {
      accessState.value = 'offline'
      return
    }
    const ctx = options.getContext()
    if (!ctx) {
      accessState.value = 'unavailable'
      return
    }
    const controller = new AbortController()
    accessController = controller
    accessState.value = 'loading'
    try {
      const raw = await scopedRpc(
        { ...ctx, signal: makeSignal(ctx.signal, controller), retry: 'read' },
        'learning_analytics_access',
      )
      if (controller.signal.aborted) return
      const parsed = learningAnalyticsAccessSchema.parse(raw)
      access.value = parsed
      const meta = learningScopeOptions(parsed, options.fixedScope)
      accessState.value =
        parsed.personal || parsed.staff || meta.companies.length > 0 ? 'ready' : 'unavailable'
    } catch {
      if (!controller.signal.aborted) accessState.value = 'error'
    }
  }

  async function fetchReportSnapshot(signal: AbortSignal): Promise<LearningAnalyticsReport | null> {
    const ctx = options.getContext()
    const currentScope = scope.value
    if (!ctx || !currentScope) return null
    const period = activePeriod.value
    const until = learningPeriodUntil(period)
    if (!until) {
      dateError.value = true
      return null
    }
    dateError.value = false
    const orgId = currentScope === 'personal' ? null : (selectedOrganisation.value?.id ?? null)
    if (currentScope === 'company' && !orgId) return null
    const raw = await scopedRpc(
      { ...ctx, signal: abortSignalAny([ctx.signal, signal]), retry: 'read' },
      'learning_analytics_report',
      {
        p_scope: currentScope,
        p_organisation_id: orgId,
        p_from: period.from,
        p_until: until,
        p_status: status.value,
        p_search: search.value,
        p_page: page.value,
      },
    )
    const parsed = learningAnalyticsReportSchema.parse(raw)
    if (currentScope === 'company' && parsed.assessment) {
      throw new Error('unexpected_company_assessment_report')
    }
    return parsed
  }

  async function loadReport() {
    reportController?.abort()
    exportError.value = ''
    if (accessState.value !== 'ready') return
    if (!scope.value) {
      report.value = undefined
      reportState.value = 'unavailable'
      return
    }
    if (!isOnline()) {
      reportState.value = 'offline'
      return
    }
    const controller = new AbortController()
    reportController = controller
    reportState.value = 'loading'
    try {
      const parsed = await fetchReportSnapshot(controller.signal)
      if (controller.signal.aborted) return
      if (!parsed) {
        report.value = undefined
        reportState.value = dateError.value ? 'ready' : 'unavailable'
        return
      }
      const pages = learningReportPages(parsed.totals.courses)
      if (page.value > pages) {
        page.value = pages
        return
      }
      report.value = parsed
      reportState.value = 'ready'
    } catch {
      if (!controller.signal.aborted) {
        report.value = undefined
        reportState.value = 'error'
      }
    }
  }

  async function runExport(format: 'csv' | 'json') {
    if (exporting.value || !report.value?.courses.length || !scope.value) return
    exportError.value = ''
    if (!isOnline()) {
      exportError.value =
        options.locale.value === 'en'
          ? 'Connect to export the current report.'
          : 'Bitte stelle eine Verbindung her, um die Auswertung zu exportieren.'
      return
    }
    const actor = options.getActorKey()
    const period = { ...activePeriod.value }
    const currentPage = page.value
    const currentScope = scope.value
    const orgId = currentScope === 'personal' ? null : (selectedOrganisation.value?.id ?? null)
    exportController?.abort()
    const controller = new AbortController()
    exportController = controller
    exporting.value = true
    try {
      const fresh = await fetchReportSnapshot(controller.signal)
      if (controller.signal.aborted || options.getActorKey() !== actor || !isOnline()) return
      if (!fresh?.courses.length) throw new Error('empty_report')
      if (format === 'csv') downloadLearningAnalyticsCsv(fresh, period, currentPage)
      else downloadLearningAnalyticsJson(fresh, period, currentPage, currentScope, orgId)
    } catch {
      if (!controller.signal.aborted) {
        exportError.value =
          options.locale.value === 'en'
            ? 'Could not export the current report.'
            : 'Die aktuelle Auswertung konnte nicht exportiert werden.'
      }
    } finally {
      if (!controller.signal.aborted) exporting.value = false
    }
  }

  function setScope(next: string) {
    if (next === 'staff' || next === 'company' || next === 'personal') {
      selectedScope.value = next
      organisationId.value = ''
      page.value = 1
    }
  }

  function setOrganisation(next: string) {
    organisationId.value = next
    page.value = 1
  }

  function setPreset(next: string) {
    if (next === 'around' || next === 'historyYear' || next === 'nextQuarter') {
      preset.value = next
      customPeriod.value = undefined
      dateError.value = false
      page.value = 1
    }
  }

  function applyCustomPeriod(from: string, through: string): boolean {
    const next = { from: from.trim(), through: through.trim() }
    if (!learningPeriodUntil(next)) {
      dateError.value = true
      return false
    }
    dateError.value = false
    customPeriod.value = next
    page.value = 1
    return true
  }

  function setStatus(next: string) {
    const parsed = learningReportStatus.safeParse(next)
    if (!parsed.success) return
    status.value = parsed.data
    page.value = 1
  }

  function applySearch() {
    search.value = searchDraft.value.trim().slice(0, 120)
    page.value = 1
  }

  function setPage(next: number) {
    const clamped = Math.max(1, Math.min(lastPage.value, Math.floor(next)))
    if (clamped !== page.value) page.value = clamped
  }

  function resetFilters() {
    organisationId.value = ''
    preset.value = 'around'
    customPeriod.value = undefined
    dateError.value = false
    status.value = 'all'
    searchDraft.value = ''
    search.value = ''
    page.value = 1
  }

  watch(
    () => options.getActorKey(),
    () => {
      access.value = undefined
      report.value = undefined
      selectedScope.value = undefined
      organisationId.value = ''
      page.value = 1
      void loadAccess()
    },
    { immediate: true },
  )

  watch(
    [
      accessState,
      scope,
      () => selectedOrganisation.value?.id ?? '',
      () => activePeriod.value.from,
      () => activePeriod.value.through,
      status,
      search,
      page,
    ],
    () => {
      if (accessState.value === 'ready') void loadReport()
    },
    { immediate: true },
  )

  onScopeDispose(abortAll)

  return {
    access,
    accessState,
    report,
    reportState,
    scopes: computed(() => scopeMeta.value.scopes),
    scope,
    organisations,
    selectedOrganisation,
    zone,
    preset,
    customPeriod,
    activePeriod,
    status,
    searchDraft,
    search,
    page,
    lastPage,
    dateError,
    exporting,
    exportError,
    hasAccess,
    companyScopeAmbiguous,
    activeFilterCount,
    setScope,
    setOrganisation,
    setPreset,
    applyCustomPeriod,
    setStatus,
    applySearch,
    setPage,
    resetFilters,
    retryAccess: loadAccess,
    retryReport: loadReport,
    exportCsv: () => runExport('csv'),
    exportJson: () => runExport('json'),
  }
}
