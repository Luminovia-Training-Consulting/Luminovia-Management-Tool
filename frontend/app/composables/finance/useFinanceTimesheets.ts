import { addDays, addMonths, format, startOfMonth, subDays, subMonths } from 'date-fns'
import {
  computed,
  onMounted,
  onScopeDispose,
  reactive,
  ref,
  shallowRef,
  watch,
  type ComputedRef,
  type Ref,
} from 'vue'
import type { FinanceExportOption } from '~/components/molecules/FinanceExportMenu.vue'
import { saveBlob } from '~/lib/document-download'
import type { FinanceMode } from '~/lib/finance'
import { runBounded } from '~/lib/finance-actions'
import { deCollator, formatDateTimeDe } from '~/lib/format-cache'
import { invalidateDomainQueries, portalDomainKey, swrPortalQuery } from '~/lib/query-client'
import type { RequestContext } from '~/lib/scoped-rpc'
import { fromSelectValue, selectItem } from '~/lib/select-items'
import {
  defaultTimesheetPeriod,
  exportTimesheetsCsv,
  fetchTimesheetHistory,
  fetchTimesheets,
  fromLocalDatetimeInput,
  isValidTimesheetPeriod,
  manageTimesheet,
  saveTimesheet,
  timesheetActionLabels,
  timesheetError,
  timesheetSavePayloadSchema,
  timesheetStateLabels,
  toLocalDatetimeInput,
  type Timesheet,
  type TimesheetAction,
  type TimesheetHistoryEntry,
  type TimesheetSession,
  type TimesheetState,
} from '~/lib/timesheets'
import { safeRandomUuid } from '~/lib/random-uuid'

export type TimesheetSortOrder = 'date_desc' | 'date_asc' | 'minutes_desc' | 'title_asc'
export type TimesheetPeriodPreset = 'this_month' | 'last_month' | 'last_30' | 'last_90'

export interface FinanceTimesheetsProps {
  mode: FinanceMode
}

export interface FinanceTimesheetsInitialQuery {
  from?: string
  until?: string
  timesheet?: string
}

export interface FinanceTimesheetsDeps {
  client: RequestContext['client'] | null | undefined
  session: Ref<RequestContext['session'] | null | undefined>
  permissions: Ref<readonly string[]> | ComputedRef<readonly string[]>
  authenticated: Ref<boolean> | ComputedRef<boolean>
  initialQuery?: FinanceTimesheetsInitialQuery
}

export function timesheetStateColor(state: TimesheetState) {
  if (state === 'approved') return 'success'
  if (state === 'submitted') return 'warning'
  if (state === 'rejected') return 'error'
  return 'neutral'
}

export const timesheetHistoryActionLabels: Record<string, string> = {
  saved: 'Gespeichert',
  submit: 'Eingereicht',
  approve: 'Freigegeben',
  reject: 'Abgelehnt',
  request_correction: 'Korrektur angefordert',
}

export function useFinanceTimesheets(props: FinanceTimesheetsProps, deps: FinanceTimesheetsDeps) {
  const { client, session, permissions, authenticated, initialQuery } = deps

  const actorId = computed(() => session.value?.user.id ?? '')
  const fallbackPeriod = defaultTimesheetPeriod()
  const queryFrom = initialQuery?.from?.trim() ?? ''
  const queryUntil = initialQuery?.until?.trim() ?? ''
  const hasValidQueryPeriod =
    Boolean(queryFrom && queryUntil) && isValidTimesheetPeriod(queryFrom, queryUntil)
  const period = reactive(hasValidQueryPeriod ? { from: queryFrom, until: queryUntil } : fallbackPeriod)
  const applied = shallowRef({ from: period.from, until: period.until })
  const pendingTimesheetId = ref(initialQuery?.timesheet?.trim() ?? '')
  const highlightedTimesheetId = ref(initialQuery?.timesheet?.trim() ?? '')
  const showAll = ref(props.mode === 'staff')
  const canReview = ref(false)
  const timeZone = ref('UTC')
  const items = shallowRef<Timesheet[]>([])
  const sessions = shallowRef<TimesheetSession[]>([])
  const loading = ref(false)
  const busy = ref(false)
  const failure = ref<'denied' | 'unavailable'>()
  const notice = ref('')
  const errorText = ref('')
  const loadedOnce = ref(false)

  const search = ref('')
  const sortBy = ref<TimesheetSortOrder>('date_desc')
  const sortItems: { label: string; value: TimesheetSortOrder }[] = [
    { label: 'Neueste zuerst', value: 'date_desc' },
    { label: 'Älteste zuerst', value: 'date_asc' },
    { label: 'Meiste Minuten', value: 'minutes_desc' },
    { label: 'Titel A–Z', value: 'title_asc' },
  ]
  const stateFilter = ref<'' | TimesheetState>('')
  const selectedIds = shallowRef<string[]>([])
  const selectedSet = computed(() => new Set(selectedIds.value))
  const editableSessions = computed(() => sessions.value.filter((slot) => slot.editable))
  const editableSessionItems = computed(() =>
    editableSessions.value.map((slot) =>
      selectItem(`${slot.title} · ${formatDateTimeDe(slot.starts_at, slot.time_zone)}`, slot.id),
    ),
  )
  const periodValid = computed(() => isValidTimesheetPeriod(period.from, period.until))

  const sortedItems = computed(() =>
    [...items.value].sort((a, b) => {
      if (sortBy.value === 'date_asc') return Date.parse(a.starts_at) - Date.parse(b.starts_at)
      if (sortBy.value === 'minutes_desc') return b.minutes - a.minutes
      if (sortBy.value === 'title_asc') return deCollator.compare(a.title, b.title)
      const byTime = Date.parse(b.starts_at) - Date.parse(a.starts_at)
      if (byTime !== 0) return byTime
      return deCollator.compare(a.title, b.title)
    }),
  )

  const stateCounts = computed(() => {
    const counts: Record<TimesheetState, number> = {
      draft: 0,
      submitted: 0,
      approved: 0,
      rejected: 0,
    }
    for (const item of sortedItems.value) counts[item.state]++
    return counts
  })

  const filteredItems = computed(() => {
    const term = search.value.trim().toLocaleLowerCase('de')
    return sortedItems.value.filter((item) => {
      if (stateFilter.value && item.state !== stateFilter.value) return false
      if (!term) return true
      return [item.title, item.lecturer_name, item.note, item.review_note, timesheetStateLabels[item.state]]
        .join(' ')
        .toLocaleLowerCase('de')
        .includes(term)
    })
  })

  const selectedItems = computed(() => filteredItems.value.filter((item) => selectedSet.value.has(item.id)))
  const selectedDraftItems = computed(() =>
    selectedItems.value.filter((item) => item.lecturer_id === actorId.value && item.state === 'draft'),
  )
  const selectedSubmittedItems = computed(() =>
    canReview.value ? selectedItems.value.filter((item) => item.state === 'submitted') : [],
  )
  const selectedApprovedItems = computed(() =>
    canReview.value ? selectedItems.value.filter((item) => item.state === 'approved') : [],
  )
  const summarySourceItems = computed(() =>
    selectedItems.value.length ? selectedItems.value : filteredItems.value,
  )
  const summaryMinutes = computed(() => {
    let net = 0
    let pause = 0
    for (const item of summarySourceItems.value) {
      net += item.minutes
      pause += item.break_minutes
    }
    return { net, pause, selected: selectedItems.value.length > 0 }
  })

  function applyPeriodPreset(preset: TimesheetPeriodPreset) {
    const now = new Date()
    const local = new Date(now.getFullYear(), now.getMonth(), now.getDate(), 12)
    if (preset === 'this_month') {
      const start = startOfMonth(local)
      period.from = format(start, 'yyyy-MM-dd')
      period.until = format(addMonths(start, 1), 'yyyy-MM-dd')
    } else if (preset === 'last_month') {
      const until = startOfMonth(local)
      period.from = format(subMonths(until, 1), 'yyyy-MM-dd')
      period.until = format(until, 'yyyy-MM-dd')
    } else if (preset === 'last_30') {
      const until = addDays(local, 1)
      period.from = format(subDays(until, 30), 'yyyy-MM-dd')
      period.until = format(until, 'yyyy-MM-dd')
    } else {
      const until = addDays(local, 1)
      period.from = format(subDays(until, 90), 'yyyy-MM-dd')
      period.until = format(until, 'yyyy-MM-dd')
    }
    void load()
  }

  const editorOpen = ref(false)
  const editorError = ref('')
  const editorId = ref('')
  const editorVersion = ref(0)
  const editorDraft = reactive({
    session_id: '',
    starts_local: '',
    ends_local: '',
    break_minutes: '0',
    note: '',
  })
  const editorSession = computed(() => sessions.value.find((slot) => slot.id === editorDraft.session_id))
  const editorZone = computed(() => editorSession.value?.time_zone ?? timeZone.value)

  const historyOpen = ref(false)
  const historyTarget = shallowRef<Timesheet>()
  const historyItems = shallowRef<TimesheetHistoryEntry[]>([])
  const historyLoading = ref(false)
  const historyError = ref<'denied' | 'unavailable'>()

  const decisionOpen = ref(false)
  const decisionAction = ref<'reject' | 'request_correction'>('reject')
  const decisionTargets = shallowRef<Timesheet[]>([])
  const decisionReason = ref('')
  const decisionError = ref('')
  const decisionReasonValid = computed(() => decisionReason.value.trim().length >= 5)

  let listController: AbortController | undefined
  let actionController: AbortController | undefined
  let historyController: AbortController | undefined

  function abortAll() {
    listController?.abort()
    actionController?.abort()
    historyController?.abort()
  }
  onScopeDispose(abortAll)

  function buildContext(signal: AbortSignal): RequestContext {
    if (!client || !authenticated.value || !session.value) {
      throw Object.assign(new Error('session_changed'), { status: 401 })
    }
    return {
      client,
      session: session.value,
      permissions: permissions.value,
      signal,
    }
  }

  async function load(forceAll?: boolean, forceRefresh = false) {
    if (!periodValid.value) return
    listController?.abort()
    const ctrl = new AbortController()
    listController = ctrl
    loading.value = true
    failure.value = undefined
    errorText.value = ''
    const useAll = forceAll ?? showAll.value
    try {
      const ctx = buildContext(ctrl.signal)
      const userId = ctx.session.user.id
      const cacheKey = portalDomainKey(userId, `finance:timesheets:${period.from}:${period.until}:${useAll}`)
      const applyResponse = (response: Awaited<ReturnType<typeof fetchTimesheets>>) => {
        timeZone.value = response.time_zone
        canReview.value = response.can_review
        if (!response.can_review) showAll.value = false
        items.value = response.items
        sessions.value = response.sessions
        applied.value = { from: period.from, until: period.until }
        if (pendingTimesheetId.value && response.items.some((item) => item.id === pendingTimesheetId.value)) {
          selectedIds.value = [pendingTimesheetId.value]
          highlightedTimesheetId.value = pendingTimesheetId.value
          pendingTimesheetId.value = ''
        } else {
          selectedIds.value = []
        }
        loadedOnce.value = true
      }
      if (forceRefresh) invalidateDomainQueries('finance:timesheets:')
      const response = forceRefresh
        ? await fetchTimesheets(ctx, { from: period.from, until: period.until, all: useAll })
        : await swrPortalQuery(
            cacheKey,
            30_000,
            () => fetchTimesheets(ctx, { from: period.from, until: period.until, all: useAll }),
            (fresh) => {
              if (!ctrl.signal.aborted) applyResponse(fresh)
            },
            ctrl.signal,
          )
      if (ctrl.signal.aborted) return
      applyResponse(response)
    } catch (error) {
      if (ctrl.signal.aborted) return
      failure.value = timesheetError(error) === 'denied' ? 'denied' : 'unavailable'
    } finally {
      if (listController === ctrl) {
        listController = undefined
        if (!ctrl.signal.aborted) loading.value = false
      }
    }
  }

  function toggleAllLecturers(checked: boolean) {
    if (!canReview.value || busy.value) return
    showAll.value = checked
    void load(checked)
  }

  function toggleSelection(id: string, checked: boolean) {
    const next = new Set(selectedIds.value)
    if (checked) next.add(id)
    else next.delete(id)
    selectedIds.value = [...next]
  }
  function selectAllFiltered() {
    selectedIds.value = filteredItems.value.map((item) => item.id)
  }
  function clearSelection() {
    selectedIds.value = []
  }

  function openNewEntry(slot?: TimesheetSession) {
    const target = slot ?? editableSessions.value[0]
    if (!target) return
    editorError.value = ''
    editorId.value = safeRandomUuid()
    editorVersion.value = 0
    editorDraft.session_id = target.id
    editorDraft.starts_local = toLocalDatetimeInput(target.starts_at, target.time_zone)
    editorDraft.ends_local = toLocalDatetimeInput(target.ends_at, target.time_zone)
    editorDraft.break_minutes = '0'
    editorDraft.note = ''
    editorOpen.value = true
  }

  function openEditEntry(item: Timesheet) {
    editorError.value = ''
    editorId.value = item.id
    editorVersion.value = item.version
    editorDraft.session_id = item.session_id
    editorDraft.starts_local = toLocalDatetimeInput(item.starts_at, item.time_zone)
    editorDraft.ends_local = toLocalDatetimeInput(item.ends_at, item.time_zone)
    editorDraft.break_minutes = String(item.break_minutes)
    editorDraft.note = item.note
    editorOpen.value = true
  }

  function onEditorSessionChange(value: unknown) {
    const sessionId = fromSelectValue(value)
    if (!sessionId || editorVersion.value > 0) return
    editorDraft.session_id = sessionId
    const slot = sessions.value.find((entry) => entry.id === sessionId)
    if (slot) {
      editorDraft.starts_local = toLocalDatetimeInput(slot.starts_at, slot.time_zone)
      editorDraft.ends_local = toLocalDatetimeInput(slot.ends_at, slot.time_zone)
    }
  }

  async function submitEditor() {
    if (busy.value) return
    editorError.value = ''
    const startsAt = fromLocalDatetimeInput(editorDraft.starts_local, editorZone.value)
    const endsAt = fromLocalDatetimeInput(editorDraft.ends_local, editorZone.value)
    const breakMinutes = Number.parseInt(editorDraft.break_minutes, 10)
    if (!startsAt || !endsAt || !Number.isInteger(breakMinutes) || breakMinutes < 0) {
      editorError.value = 'Bitte gültige Start-, Endzeit und Pausenminuten angeben.'
      return
    }
    const parsed = timesheetSavePayloadSchema.safeParse({
      session_id: editorDraft.session_id,
      starts_at: startsAt,
      ends_at: endsAt,
      break_minutes: breakMinutes,
      note: editorDraft.note,
    })
    if (!parsed.success) {
      editorError.value =
        'Zeitraum prüfen: Ende muss nach Beginn liegen (max. 24 Std.), Pause kürzer als Gesamtdauer.'
      return
    }
    if (Date.parse(parsed.data.ends_at) > Date.now()) {
      editorError.value = 'Die Endzeit darf nicht in der Zukunft liegen.'
      return
    }
    actionController?.abort()
    const ctrl = new AbortController()
    actionController = ctrl
    busy.value = true
    notice.value = ''
    try {
      const ctx = buildContext(ctrl.signal)
      await saveTimesheet(ctx, {
        id: editorId.value,
        expectedVersion: editorVersion.value,
        payload: parsed.data,
      })
      if (ctrl.signal.aborted) return
      editorOpen.value = false
      notice.value = 'Stundennachweis gespeichert.'
      invalidateDomainQueries('finance:timesheets:', 'finance:')
      await load(undefined, true)
    } catch (error) {
      if (ctrl.signal.aborted) return
      const kind = timesheetError(error)
      if (kind === 'denied') editorError.value = 'Keine Berechtigung für diesen Termin.'
      else if (kind === 'conflict')
        editorError.value = 'Der Eintrag wurde inzwischen geändert. Bitte lade die Ansicht neu.'
      else if (kind === 'invalid')
        editorError.value = 'Bitte prüfe die Zeiten innerhalb des Terminfensters und die Notiz.'
      else editorError.value = 'Speichern derzeit nicht möglich. Bitte versuche es erneut.'
    } finally {
      if (actionController === ctrl) {
        actionController = undefined
        if (!ctrl.signal.aborted) busy.value = false
      }
    }
  }

  async function runManageBatch(targets: readonly Timesheet[], action: TimesheetAction, reason = '') {
    if (!targets.length || busy.value) return
    actionController?.abort()
    const ctrl = new AbortController()
    actionController = ctrl
    busy.value = true
    notice.value = ''
    errorText.value = ''
    decisionError.value = ''
    let succeeded = 0
    const failedTitles: string[] = []
    try {
      const ctx = buildContext(ctrl.signal)
      await runBounded(
        targets,
        4,
        async (target) => {
          try {
            await manageTimesheet(ctx, {
              id: target.id,
              action,
              requestId: safeRandomUuid(),
              expectedVersion: target.version,
              reason,
            })
            succeeded++
          } catch {
            failedTitles.push(`${target.title} (${target.lecturer_name})`)
          }
        },
        ctrl.signal,
      )
      if (ctrl.signal.aborted) return
      if (succeeded > 0) {
        notice.value =
          succeeded === 1
            ? `1 Stundennachweis: ${timesheetActionLabels[action]}.`
            : `${succeeded} Stundennachweise: ${timesheetActionLabels[action]}.`
        invalidateDomainQueries('finance:timesheets:', 'finance:')
      }
      if (failedTitles.length) {
        errorText.value = `Nicht verarbeitet (${failedTitles.length}): ${failedTitles.join(', ')}.`
      }
      decisionOpen.value = false
      selectedIds.value = []
      await load(undefined, true)
    } catch (error) {
      if (ctrl.signal.aborted) return
      if (timesheetError(error) === 'denied') failure.value = 'denied'
      else errorText.value = 'Aktion konnte nicht abgeschlossen werden.'
    } finally {
      if (actionController === ctrl) {
        actionController = undefined
        if (!ctrl.signal.aborted) busy.value = false
      }
    }
  }

  function openDecisionDialog(targets: readonly Timesheet[], action: 'reject' | 'request_correction') {
    if (!targets.length || busy.value) return
    decisionTargets.value = [...targets]
    decisionAction.value = action
    decisionReason.value = ''
    decisionError.value = ''
    decisionOpen.value = true
  }

  function confirmDecision() {
    if (!decisionReasonValid.value || !decisionTargets.value.length) {
      decisionError.value = 'Bitte eine Begründung mit mindestens 5 Zeichen eingeben.'
      return
    }
    void runManageBatch(decisionTargets.value, decisionAction.value, decisionReason.value.trim())
  }

  async function openHistory(item: Timesheet) {
    historyController?.abort()
    const ctrl = new AbortController()
    historyController = ctrl
    historyTarget.value = item
    historyItems.value = []
    historyError.value = undefined
    historyLoading.value = true
    historyOpen.value = true
    try {
      const ctx = buildContext(ctrl.signal)
      const entries = await fetchTimesheetHistory(ctx, item.id)
      if (!ctrl.signal.aborted) historyItems.value = entries
    } catch (error) {
      if (!ctrl.signal.aborted) {
        historyError.value = timesheetError(error) === 'denied' ? 'denied' : 'unavailable'
      }
    } finally {
      if (historyController === ctrl) {
        historyController = undefined
        if (!ctrl.signal.aborted) historyLoading.value = false
      }
    }
  }

  function exportCsv() {
    const targets = selectedItems.value.length ? selectedItems.value : filteredItems.value
    if (!targets.length) return
    exportTimesheetsCsv(targets, applied.value.from, applied.value.until)
  }

  function exportJson() {
    const targets = selectedItems.value.length ? selectedItems.value : filteredItems.value
    if (!targets.length) return
    saveBlob(
      new Blob([JSON.stringify(targets, null, 2)], { type: 'application/json;charset=utf-8' }),
      `luminovia-stundennachweise-${applied.value.from}-${applied.value.until}.json`,
    )
  }

  function onExportSelect(formatOption: FinanceExportOption) {
    if (formatOption === 'csv') exportCsv()
    else if (formatOption === 'json') exportJson()
    else if (formatOption === 'print') window.print()
  }

  watch(filteredItems, (next) => {
    const valid = new Set(next.map((item) => item.id))
    selectedIds.value = selectedIds.value.filter((id) => valid.has(id))
  })

  watch(
    () => props.mode,
    (nextMode) => {
      const nextAll = nextMode === 'staff'
      showAll.value = nextAll
      void load(nextAll)
    },
  )

  onMounted(() => {
    void load(props.mode === 'staff')
  })

  return {
    actorId,
    period,
    highlightedTimesheetId,
    showAll,
    canReview,
    timeZone,
    loading,
    busy,
    failure,
    notice,
    errorText,
    loadedOnce,
    search,
    sortBy,
    sortItems,
    stateFilter,
    selectedSet,
    editableSessions,
    editableSessionItems,
    periodValid,
    sortedItems,
    stateCounts,
    filteredItems,
    selectedItems,
    selectedDraftItems,
    selectedSubmittedItems,
    selectedApprovedItems,
    summaryMinutes,
    applyPeriodPreset,
    editorOpen,
    editorError,
    editorVersion,
    editorDraft,
    editorSession,
    editorZone,
    historyOpen,
    historyTarget,
    historyItems,
    historyLoading,
    historyError,
    decisionOpen,
    decisionAction,
    decisionTargets,
    decisionReason,
    decisionError,
    decisionReasonValid,
    load,
    toggleAllLecturers,
    toggleSelection,
    selectAllFiltered,
    clearSelection,
    openNewEntry,
    openEditEntry,
    onEditorSessionChange,
    submitEditor,
    runManageBatch,
    openDecisionDialog,
    confirmDecision,
    openHistory,
    onExportSelect,
  }
}
