import type { DropdownMenuItem } from '@nuxt/ui'
import { addDays, addMonths, addQuarters, format, startOfMonth, startOfQuarter } from 'date-fns'
import { computed, onScopeDispose, ref, shallowRef, watch } from 'vue'
import { dateTime } from '../../../shared/courses/dates'
import { validZone } from '../../../shared/courses/instants'
import { abortSignalAny } from '~/lib/abort-signal'
import { adminFailure, type AdminContext } from '~/lib/admin'
import {
  confirmedFinance,
  controlReport,
  defaultPeriod,
  queueGroups,
  validPeriod,
  type ControlCenter,
} from '~/lib/control'
import { downloadCsv } from '~/lib/csv-export'
import { saveBlob } from '~/lib/document-download'
import { exportForecast } from '~/lib/finance-forecast'
import { getDateTimeFormatter } from '~/lib/format-cache'
import {
  invalidatePortalQueriesForUser,
  peekPortalQuery,
  portalDomainKey,
  swrPortalQuery,
} from '~/lib/query-client'
import { toneAt, type Tone } from '~/lib/tones'

export type ControlSectionKey = 'operations' | 'training' | 'finance' | 'startPlanning'
export type ControlPeriodPresetId = 'this-month' | 'next-30-days' | 'this-quarter'
export type ControlQueueItem = { title: string; detail: string; to: string }
export type ControlMappedGroup = {
  group: { title: string; items: ControlQueueItem[] }
  accent: Tone
}

type ControlPrefs = {
  sections: Record<ControlSectionKey, boolean>
  onlyActiveSections?: boolean
  queues: Record<string, boolean>
}

const defaultSectionState: Record<ControlSectionKey, boolean> = {
  operations: true,
  training: false,
  finance: true,
  startPlanning: true,
}

export const CONTROL_PERIOD_PRESETS: readonly { id: ControlPeriodPresetId; label: string }[] = [
  { id: 'this-month', label: 'Dieser Monat' },
  { id: 'next-30-days', label: 'Nächste 30 Tage' },
  { id: 'this-quarter', label: 'Dieses Quartal' },
]

const CONTROL_SWR_TTL_MS = 60_000

const monthFormatter = getDateTimeFormatter('de-DE', {
  month: 'long',
  year: 'numeric',
  timeZone: 'UTC',
})

export function formatControlMonth(value: string) {
  const key = value.slice(0, 7)
  const parsed = new Date(key + '-01T00:00:00Z')
  return Number.isNaN(parsed.getTime()) ? key : monthFormatter.format(parsed)
}

function prefsKey(userId: string) {
  return `luminovia.control-center.sections:${userId}`
}

function loadPrefs(userId: string): ControlPrefs | null {
  if (!userId) return null
  try {
    if (typeof localStorage === 'undefined') return null
    const raw = localStorage.getItem(prefsKey(userId))
    if (!raw) return null
    const parsed: unknown = JSON.parse(raw)
    if (typeof parsed !== 'object' || parsed === null) return null
    const record = parsed as Record<string, unknown>
    const rawSections =
      typeof record.sections === 'object' && record.sections !== null
        ? (record.sections as Record<string, unknown>)
        : {}
    const rawQueues =
      typeof record.queues === 'object' && record.queues !== null
        ? (record.queues as Record<string, unknown>)
        : {}
    const queues: Record<string, boolean> = {}
    for (const [key, val] of Object.entries(rawQueues)) {
      if (typeof val === 'boolean') queues[key] = val
    }
    return {
      sections: {
        operations:
          typeof rawSections.operations === 'boolean'
            ? rawSections.operations
            : defaultSectionState.operations,
        training:
          typeof rawSections.training === 'boolean' ? rawSections.training : defaultSectionState.training,
        finance: typeof rawSections.finance === 'boolean' ? rawSections.finance : defaultSectionState.finance,
        startPlanning:
          typeof rawSections.startPlanning === 'boolean'
            ? rawSections.startPlanning
            : defaultSectionState.startPlanning,
      },
      onlyActiveSections:
        typeof record.onlyActiveSections === 'boolean' ? record.onlyActiveSections : undefined,
      queues,
    }
  } catch {
    return null
  }
}

function savePrefs(userId: string, prefs: ControlPrefs) {
  if (!userId) return
  try {
    if (typeof localStorage === 'undefined') return
    localStorage.setItem(prefsKey(userId), JSON.stringify(prefs))
  } catch {
    // Ignore storage quota or private browsing errors.
  }
}

export function useControlCenter(
  ctx: AdminContext,
  onNotifyError: (title: string, description: string) => void,
) {
  const initialPrefs = loadPrefs(ctx.session.user.id)
  const hasSavedOnlyActive = ref(initialPrefs?.onlyActiveSections !== undefined)
  const sectionOpen = ref<Record<ControlSectionKey, boolean>>(
    initialPrefs?.sections ?? { ...defaultSectionState },
  )
  const queueOpen = ref<Record<string, boolean>>(initialPrefs?.queues ?? {})
  const onlyActiveSections = ref(initialPrefs?.onlyActiveSections ?? false)

  function persistPrefs() {
    savePrefs(ctx.session.user.id, {
      sections: { ...sectionOpen.value },
      onlyActiveSections: hasSavedOnlyActive.value ? onlyActiveSections.value : undefined,
      queues: { ...queueOpen.value },
    })
  }

  watch(sectionOpen, persistPrefs, { deep: true })
  watch(queueOpen, persistPrefs, { deep: true })

  function toggleOnlyActive() {
    hasSavedOnlyActive.value = true
    onlyActiveSections.value = !onlyActiveSections.value
    persistPrefs()
  }

  function showAllSectionsFromPill() {
    hasSavedOnlyActive.value = true
    onlyActiveSections.value = false
    persistPrefs()
  }

  function isQueueOpen(title: string) {
    return queueOpen.value[title] ?? true
  }

  function setQueueOpen(title: string, value: boolean) {
    queueOpen.value = { ...queueOpen.value, [title]: value }
  }

  function presetRange(id: ControlPeriodPresetId) {
    const safeZone = validZone(ctx.zone) ? ctx.zone : 'UTC'
    const parts = getDateTimeFormatter('en-US', {
      timeZone: safeZone,
      year: 'numeric',
      month: '2-digit',
      day: '2-digit',
    }).formatToParts(Date.now())
    let year = 0
    let month = 0
    let day = 0
    for (const part of parts) {
      if (part.type === 'year') year = Number(part.value)
      else if (part.type === 'month') month = Number(part.value)
      else if (part.type === 'day') day = Number(part.value)
    }
    const now = new Date(year, month - 1, day, 12)
    switch (id) {
      case 'this-month': {
        const start = startOfMonth(now)
        return { from: format(start, 'yyyy-MM-dd'), until: format(addMonths(start, 1), 'yyyy-MM-dd') }
      }
      case 'next-30-days':
        return { from: format(now, 'yyyy-MM-dd'), until: format(addDays(now, 30), 'yyyy-MM-dd') }
      case 'this-quarter': {
        const start = startOfQuarter(now)
        return { from: format(start, 'yyyy-MM-dd'), until: format(addQuarters(start, 1), 'yyyy-MM-dd') }
      }
    }
  }

  const draft = ref(defaultPeriod(ctx.zone))
  const period = shallowRef({ ...draft.value })
  const search = ref('')
  const report = shallowRef<ControlCenter>()
  const finance = shallowRef<Awaited<ReturnType<typeof confirmedFinance>>>()
  const financePeriodKey = ref('')
  const startPlanCount = ref<number>()
  const refreshTick = ref(0)
  let hasRefreshedOnce = false
  const error = ref<'unavailable' | 'denied'>()
  const financeError = ref(false)
  const financeExportError = ref('')
  const refreshing = ref(false)
  const exporting = ref(false)

  function isPresetActive(id: ControlPeriodPresetId) {
    const range = presetRange(id)
    return draft.value.from === range.from && draft.value.until === range.until
  }

  function applyPreset(id: ControlPeriodPresetId) {
    if (exporting.value) return
    draft.value = presetRange(id)
    void refresh()
  }

  const has = (permission: string) => ctx.permissions.includes(permission)
  const showTrainingSection = computed(() => has('courses.manage') || has('finance.gross.read'))
  const showFinanceSection = computed(() => has('finance.manage'))
  const showStartSection = computed(() => has('courses.manage'))

  const visibleSectionKeys = computed<ControlSectionKey[]>(() => [
    'operations',
    ...(showTrainingSection.value ? (['training'] as const) : []),
    ...(showFinanceSection.value ? (['finance'] as const) : []),
    ...(showStartSection.value ? (['startPlanning'] as const) : []),
  ])

  const allSectionsOpen = computed(() => visibleSectionKeys.value.every((key) => sectionOpen.value[key]))
  function toggleAllSections() {
    const next = !allSectionsOpen.value
    const updated = { ...sectionOpen.value }
    for (const key of visibleSectionKeys.value) updated[key] = next
    sectionOpen.value = updated
  }

  const groups = computed(() => (report.value ? queueGroups(report.value, ctx.permissions) : []))
  const openQueueCount = computed(() => groups.value.reduce((sum, group) => sum + group.items.length, 0))
  const activeSections = computed(
    () =>
      groups.value.filter((group) => group.items.length > 0).length +
      ((report.value?.requests.length ?? 0) > 0 ? 1 : 0),
  )
  const requests = computed<ControlQueueItem[]>(() => {
    const query = search.value.trim().toLocaleLowerCase('de')
    const data = report.value
    if (!data) return []
    return data.requests
      .filter(
        (r) =>
          !query || [r.title, r.organisation_name].some((v) => v.toLocaleLowerCase('de').includes(query)),
      )
      .map((item) => ({
        title: item.title,
        detail: item.organisation_name + ' · ' + dateTime(item.created_at, 'de', data.time_zone),
        to: item.job_id ? '/jobs/' + item.job_id : has('finance.gross.read') ? '/courses' : '',
      }))
  })
  const mappedGroups = computed<ControlMappedGroup[]>(() => {
    const query = search.value.trim().toLocaleLowerCase('de')
    return groups.value.map((group, index) => {
      const groupMatches = !query || group.title.toLocaleLowerCase('de').includes(query)
      const items = groupMatches
        ? group.items
        : group.items.filter((item) =>
            [item.title, item.detail].some((val) => val.toLocaleLowerCase('de').includes(query)),
          )
      return { group: { ...group, items }, accent: toneAt(index + 1) }
    })
  })
  const filteredGroups = computed(() =>
    mappedGroups.value.filter(({ group }) => !onlyActiveSections.value || group.items.length > 0),
  )
  const showRequestsSection = computed(() => !onlyActiveSections.value || requests.value.length > 0)
  const hiddenEmptyQueues = computed(() => {
    if (!onlyActiveSections.value) return []
    return [
      ...(requests.value.length === 0 ? ['Unternehmensanfragen'] : []),
      ...mappedGroups.value.filter(({ group }) => group.items.length === 0).map(({ group }) => group.title),
    ]
  })

  function exportOverviewCsv() {
    if (!report.value) return
    try {
      const rows: string[][] = [
        ...(showRequestsSection.value
          ? requests.value.map((item) => ['Unternehmensanfragen', item.title, item.detail, item.to])
          : []),
        ...filteredGroups.value.flatMap(({ group }) =>
          group.items.map((item) => [group.title, item.title, item.detail, item.to]),
        ),
      ]
      downloadCsv('luminovia-leitstand.csv', ['Bereich', 'Eintrag', 'Detail', 'Link'], rows)
    } catch {
      onNotifyError(
        'CSV-Export fehlgeschlagen',
        'Der Export konnte nicht erstellt werden. Die Übersicht bleibt sichtbar.',
      )
    }
  }

  function exportOverviewJson() {
    if (!report.value) return
    try {
      saveBlob(
        new Blob(
          [
            JSON.stringify(
              {
                exported_at: new Date().toISOString(),
                period: period.value,
                requests: showRequestsSection.value ? requests.value : [],
                groups: filteredGroups.value.map(({ group }) => ({
                  title: group.title,
                  items: group.items,
                })),
                finance: finance.value ?? null,
              },
              null,
              2,
            ),
          ],
          { type: 'application/json' },
        ),
        'luminovia-leitstand.json',
      )
    } catch {
      onNotifyError(
        'JSON-Export fehlgeschlagen',
        'Der Export konnte nicht erstellt werden. Die Übersicht bleibt sichtbar.',
      )
    }
  }

  function printOverview() {
    if (typeof window !== 'undefined') window.print()
  }

  const exportMenuItems = computed<DropdownMenuItem[][]>(() => [
    [
      {
        label: 'CSV-Export',
        icon: 'i-lucide-download',
        disabled: !report.value,
        onSelect: exportOverviewCsv,
      },
      {
        label: 'JSON-Export',
        icon: 'i-lucide-file-json',
        disabled: !report.value,
        onSelect: exportOverviewJson,
      },
    ],
    [{ label: 'Drucken', icon: 'i-lucide-printer', onSelect: printOverview }],
  ])

  let controller: AbortController | undefined
  let financeController: AbortController | undefined
  onScopeDispose(() => {
    controller?.abort()
    financeController?.abort()
  })

  async function loadFinance(
    targetPeriod: { from: string; until: string },
    signal: AbortSignal,
    force = false,
  ) {
    if (!showFinanceSection.value) return
    const key = `${targetPeriod.from}:${targetPeriod.until}`
    const cacheKey = portalDomainKey(ctx.session.user.id, `control-center:finance:${key}`)
    if (force) invalidatePortalQueriesForUser(ctx.session.user.id, `control-center:finance:${key}`)
    else {
      const cached = peekPortalQuery<Awaited<ReturnType<typeof confirmedFinance>>>(cacheKey)
      if (cached) {
        finance.value = cached
        financePeriodKey.value = key
      }
    }
    financeController?.abort()
    const current = new AbortController()
    financeController = current
    const combined = abortSignalAny([current.signal, signal, ctx.signal])
    financeError.value = false
    financeExportError.value = ''
    try {
      const nextFinance = await swrPortalQuery(
        cacheKey,
        CONTROL_SWR_TTL_MS,
        (reqSignal) =>
          confirmedFinance({ ...ctx, signal: abortSignalAny([combined, reqSignal]) }, targetPeriod),
        (fresh) => {
          if (!combined.aborted) {
            finance.value = fresh
            financePeriodKey.value = key
          }
        },
        combined,
      )
      if (!combined.aborted) {
        finance.value = nextFinance
        financePeriodKey.value = key
      }
    } catch {
      if (!combined.aborted) financeError.value = true
    } finally {
      if (financeController === current) financeController = undefined
    }
  }

  function refreshFinance() {
    if (!controller) {
      void refresh(true)
      return
    }
    void loadFinance(period.value, controller.signal, true)
  }

  watch(
    () => sectionOpen.value.finance,
    (isOpen) => {
      const key = `${period.value.from}:${period.value.until}`
      if (isOpen && showFinanceSection.value && financePeriodKey.value !== key && controller) {
        void loadFinance(period.value, controller.signal)
      }
    },
  )

  async function refresh(force = false) {
    if (!validPeriod(draft.value) || exporting.value) return
    controller?.abort()
    financeController?.abort()
    const current = new AbortController()
    controller = current
    const scoped = { ...ctx, signal: abortSignalAny([current.signal, ctx.signal]) }
    const nextPeriod = { ...draft.value }
    period.value = nextPeriod
    const periodKey = `${nextPeriod.from}:${nextPeriod.until}`
    const reportCacheKey = portalDomainKey(ctx.session.user.id, `control-center:report:${periodKey}`)
    if (force || hasRefreshedOnce) {
      refreshTick.value++
    }
    hasRefreshedOnce = true
    if (force) {
      invalidatePortalQueriesForUser(ctx.session.user.id, `control-center:report:${periodKey}`)
    } else {
      const cached = peekPortalQuery<ControlCenter>(reportCacheKey)
      if (cached) {
        report.value = cached
        if (!hasSavedOnlyActive.value) {
          const hasActive =
            cached.requests.length > 0 || queueGroups(cached, ctx.permissions).some((g) => g.items.length > 0)
          onlyActiveSections.value = hasActive
        }
      }
    }
    refreshing.value = true
    error.value = undefined
    financeError.value = false
    financeExportError.value = ''
    if (financePeriodKey.value !== periodKey) {
      finance.value = undefined
      financePeriodKey.value = ''
    }
    const applyReport = (nextReport: ControlCenter) => {
      if (scoped.signal.aborted) return
      report.value = nextReport
      if (!hasSavedOnlyActive.value) {
        const hasActive =
          nextReport.requests.length > 0 ||
          queueGroups(nextReport, ctx.permissions).some((g) => g.items.length > 0)
        onlyActiveSections.value = hasActive
      }
    }
    const reportTask = swrPortalQuery(
      reportCacheKey,
      CONTROL_SWR_TTL_MS,
      (reqSignal) =>
        controlReport({ ...scoped, signal: abortSignalAny([scoped.signal, reqSignal]) }, nextPeriod),
      applyReport,
      scoped.signal,
    ).then(applyReport)
    const financeTask =
      showFinanceSection.value && sectionOpen.value.finance
        ? loadFinance(nextPeriod, scoped.signal, force)
        : Promise.resolve()
    const [reportResult] = await Promise.allSettled([reportTask, financeTask])
    if (reportResult.status === 'rejected' && !scoped.signal.aborted) {
      error.value = adminFailure(reportResult.reason)
    }
    if (controller === current) refreshing.value = false
  }

  async function download() {
    if (exporting.value || !controller) return
    exporting.value = true
    financeExportError.value = ''
    const signal = abortSignalAny([controller.signal, ctx.signal])
    try {
      const latest = await confirmedFinance({ ...ctx, signal }, period.value)
      signal.throwIfAborted()
      exportForecast(latest)
    } catch {
      if (!signal.aborted) {
        const offline = typeof navigator !== 'undefined' && !navigator.onLine
        const description = offline
          ? 'Keine Internetverbindung. Der CSV-Export konnte nicht erstellt werden.'
          : 'Der CSV-Export konnte nicht erstellt werden. Die Tabelle bleibt sichtbar.'
        financeExportError.value = description
        onNotifyError('CSV-Export fehlgeschlagen', description)
      }
    } finally {
      exporting.value = false
    }
  }

  void refresh()

  return {
    sectionOpen,
    onlyActiveSections,
    toggleOnlyActive,
    showAllSectionsFromPill,
    isQueueOpen,
    setQueueOpen,
    isPresetActive,
    applyPreset,
    has,
    showTrainingSection,
    showFinanceSection,
    showStartSection,
    allSectionsOpen,
    toggleAllSections,
    draft,
    period,
    search,
    report,
    finance,
    startPlanCount,
    refreshTick,
    error,
    financeError,
    financeExportError,
    refreshing,
    exporting,
    groups,
    openQueueCount,
    activeSections,
    requests,
    filteredGroups,
    showRequestsSection,
    hiddenEmptyQueues,
    exportMenuItems,
    refresh,
    refreshFinance,
    download,
  }
}
