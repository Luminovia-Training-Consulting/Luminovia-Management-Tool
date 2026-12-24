<script setup lang="ts">
import { addDays, addMonths, format, startOfMonth, subDays, subMonths } from 'date-fns'
import { computed, onMounted, onScopeDispose, reactive, ref, shallowRef, watch } from 'vue'
import JsonPreview from '~/components/atoms/JsonPreview.vue'
import SearchField from '~/components/atoms/SearchField.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import BulkSelectionBar from '~/components/molecules/BulkSelectionBar.vue'
import FinanceExportMenu, { type FinanceExportOption } from '~/components/molecules/FinanceExportMenu.vue'
import { fromSelectValue, selectItem, toSelectValue } from '~/lib/select-items'
import { portalCardClass } from '~/lib/tones'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import { saveBlob } from '~/lib/document-download'
import { runBounded } from '~/lib/finance-actions'
import { deCollator, formatDateTimeDe } from '~/lib/format-cache'
import type { FinanceMode } from '~/lib/finance'
import { invalidateDomainQueries, portalDomainKey, swrPortalQuery } from '~/lib/query-client'
import type { RequestContext } from '~/lib/scoped-rpc'
import {
  defaultTimesheetPeriod,
  exportTimesheetsCsv,
  fetchTimesheetHistory,
  fetchTimesheets,
  formatTimesheetMinutes,
  fromLocalDatetimeInput,
  isValidTimesheetPeriod,
  manageTimesheet,
  saveTimesheet,
  timesheetActionLabels,
  timesheetError,
  timesheetSavePayloadSchema,
  timesheetStateLabels,
  timesheetStates,
  toLocalDatetimeInput,
  type Timesheet,
  type TimesheetAction,
  type TimesheetHistoryEntry,
  type TimesheetSession,
  type TimesheetState,
} from '~/lib/timesheets'

const props = defineProps<{ mode: FinanceMode }>()
const client = usePortal()
const { session, permissions, authenticated } = usePortalAuth()

const actorId = computed(() => session.value?.user.id ?? '')
const period = reactive(defaultTimesheetPeriod())
const applied = shallowRef({ from: period.from, until: period.until })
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
const sortBy = ref<'date_desc' | 'date_asc' | 'minutes_desc' | 'title_asc'>('date_desc')
const sortItems: { label: string; value: 'date_desc' | 'date_asc' | 'minutes_desc' | 'title_asc' }[] = [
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

function applyPeriodPreset(preset: 'this_month' | 'last_month' | 'last_30' | 'last_90') {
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

function stateColor(state: TimesheetState) {
  if (state === 'approved') return 'success'
  if (state === 'submitted') return 'warning'
  if (state === 'rejected') return 'error'
  return 'neutral'
}

const historyActionLabels: Record<string, string> = {
  saved: 'Gespeichert',
  submit: 'Eingereicht',
  approve: 'Freigegeben',
  reject: 'Abgelehnt',
  request_correction: 'Korrektur angefordert',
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
      selectedIds.value = []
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
    const kind = timesheetError(error)
    failure.value = kind === 'denied' ? 'denied' : 'unavailable'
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
  editorId.value = crypto.randomUUID()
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
            requestId: crypto.randomUUID(),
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
    const kind = timesheetError(error)
    if (kind === 'denied') failure.value = 'denied'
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

function printSummary() {
  window.print()
}

function onExportSelect(format: FinanceExportOption) {
  if (format === 'csv') exportCsv()
  else if (format === 'json') exportJson()
  else if (format === 'print') printSummary()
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
</script>

<template>
  <section class="space-y-4" aria-label="Stundennachweise">
    <UCard :class="[portalCardClass({ accent: 'blue' }), 'rounded-2xl']" :ui="{ body: 'space-y-3 p-4' }">
      <div class="flex flex-wrap items-center justify-between gap-2">
        <div class="flex items-center gap-2">
          <UIcon name="i-lucide-clock" class="size-5 text-tone" aria-hidden="true" />
          <h2 class="font-display text-lg font-semibold tracking-tight">Stundennachweise</h2>
        </div>
        <div class="flex flex-wrap gap-2 print:hidden">
          <UButton
            v-if="editableSessions.length"
            size="sm"
            color="primary"
            variant="solid"
            icon="i-lucide-plus"
            class="rounded-full"
            :disabled="busy || loading"
            @click="openNewEntry()"
          >
            Stunden erfassen
          </UButton>
          <FinanceExportMenu
            :options="filteredItems.length ? ['csv', 'json', 'print'] : ['print']"
            :label="selectedItems.length ? `Exportieren (${selectedItems.length})` : 'Exportieren'"
            :disabled="busy"
            @select="onExportSelect"
          />
        </div>
      </div>

      <div class="flex flex-wrap gap-1.5" role="group" aria-label="Zeitraum-Schnellauswahl">
        <UButton
          type="button"
          size="sm"
          color="neutral"
          variant="outline"
          class="rounded-full"
          :disabled="loading || busy"
          @click="applyPeriodPreset('this_month')"
        >
          Diesen Monat
        </UButton>
        <UButton
          type="button"
          size="sm"
          color="neutral"
          variant="outline"
          class="rounded-full"
          :disabled="loading || busy"
          @click="applyPeriodPreset('last_month')"
        >
          Letzten Monat
        </UButton>
        <UButton
          type="button"
          size="sm"
          color="neutral"
          variant="outline"
          class="rounded-full"
          :disabled="loading || busy"
          @click="applyPeriodPreset('last_30')"
        >
          Letzte 30 Tage
        </UButton>
        <UButton
          type="button"
          size="sm"
          color="neutral"
          variant="outline"
          class="rounded-full"
          :disabled="loading || busy"
          @click="applyPeriodPreset('last_90')"
        >
          Letzte 90 Tage
        </UButton>
      </div>

      <form class="flex flex-wrap items-end gap-3 text-sm" @submit.prevent="load(undefined, true)">
        <label class="grid min-w-36 gap-1 font-medium">
          Von
          <UInput v-model="period.from" type="date" required :disabled="loading || busy" />
        </label>
        <label class="grid min-w-36 gap-1 font-medium">
          Bis (exklusiv)
          <UInput v-model="period.until" type="date" required :disabled="loading || busy" />
        </label>
        <UButton
          type="submit"
          color="primary"
          variant="soft"
          class="rounded-full ring-1 ring-inset ring-primary/25"
          :disabled="!periodValid || loading || busy"
        >
          Aktualisieren
        </UButton>
        <UCheckbox
          v-if="canReview"
          :model-value="showAll"
          :disabled="loading || busy"
          label="Alle Dozenten"
          @update:model-value="toggleAllLecturers($event === true)"
        />
      </form>
      <UAlert
        v-if="!periodValid"
        color="warning"
        variant="soft"
        role="alert"
        title="Bitte einen gültigen Zeitraum von 1 bis 93 Tagen wählen."
      />
    </UCard>

    <UAlert v-if="notice" color="success" variant="soft" role="status" :title="notice" />
    <UAlert v-if="errorText" color="error" variant="soft" role="alert" :title="errorText" />

    <AsyncState v-if="failure" :state="failure" @retry="load(undefined, true)" />
    <AsyncState v-else-if="loading && !loadedOnce" state="loading" variant="rows" :count="4" />
    <template v-else>
      <UCard
        v-if="editableSessions.length"
        :class="[portalCardClass({ accent: 'mint' }), 'rounded-2xl']"
        :ui="{ body: 'space-y-3 p-4' }"
      >
        <h3 class="font-display text-base font-semibold tracking-tight">
          Erfasste Termine ({{ editableSessions.length }})
        </h3>
        <ul class="divide-y divide-hairline/80">
          <li
            v-for="slot in editableSessions"
            :key="slot.id"
            class="list-row-virtual flex flex-wrap items-center justify-between gap-2 py-2.5 text-sm wrap-anywhere"
          >
            <div class="min-w-0">
              <strong class="font-medium">{{ slot.title }}</strong>
              <p class="text-xs text-muted-foreground tabular-nums">
                {{ formatDateTimeDe(slot.starts_at, slot.time_zone) }} –
                {{ formatDateTimeDe(slot.ends_at, slot.time_zone) }} · {{ slot.time_zone }}
              </p>
            </div>
            <UButton
              size="sm"
              color="neutral"
              variant="outline"
              class="rounded-full"
              :disabled="busy"
              @click="openNewEntry(slot)"
            >
              Erfassen
            </UButton>
          </li>
        </ul>
      </UCard>

      <UCard
        v-if="sortedItems.length"
        :class="[portalCardClass({ accent: 'blue' }), 'rounded-2xl']"
        :ui="{ body: 'space-y-3 p-4' }"
      >
        <div class="flex flex-wrap items-center gap-2">
          <SearchField
            v-model="search"
            label="Stundennachweise suchen"
            placeholder="Termin, Dozent, Notiz …"
            maxlength="120"
            class="min-w-44 flex-1 basis-52"
          />
          <USelect
            v-model="sortBy"
            :items="sortItems"
            value-key="value"
            label-key="label"
            aria-label="Sortierung"
            class="max-w-44"
            :disabled="loading || busy"
          />
          <div class="flex flex-wrap gap-1.5" role="group" aria-label="Statusfilter">
            <UButton
              type="button"
              size="sm"
              class="rounded-full"
              :color="stateFilter === '' ? 'primary' : 'neutral'"
              :variant="stateFilter === '' ? 'solid' : 'outline'"
              @click="stateFilter = ''"
            >
              Alle ({{ sortedItems.length }})
            </UButton>
            <UButton
              v-for="s in timesheetStates"
              :key="s"
              type="button"
              size="sm"
              class="rounded-full"
              :color="stateFilter === s ? 'primary' : 'neutral'"
              :variant="stateFilter === s ? 'solid' : 'outline'"
              @click="stateFilter = s"
            >
              {{ timesheetStateLabels[s] }} ({{ stateCounts[s] }})
            </UButton>
          </div>
        </div>
        <div class="flex flex-wrap items-center justify-between gap-2 text-sm">
          <UCheckbox
            v-if="filteredItems.length"
            :model-value="filteredItems.length > 0 && selectedItems.length === filteredItems.length"
            :disabled="busy"
            :label="`Alle auswählen (${filteredItems.length})`"
            @update:model-value="$event === true ? selectAllFiltered() : clearSelection()"
          />
          <UBadge color="neutral" variant="outline" class="tabular-nums" aria-live="polite">
            {{ summaryMinutes.selected ? 'Auswahl' : 'Gefiltert' }}: Netto
            {{ formatTimesheetMinutes(summaryMinutes.net) }} · Pause
            {{ formatTimesheetMinutes(summaryMinutes.pause) }}
          </UBadge>
        </div>
      </UCard>

      <BulkSelectionBar
        :count="selectedItems.length"
        :total="filteredItems.length"
        :busy="busy"
        @select-all="selectAllFiltered"
        @clear="clearSelection"
      >
        <UBadge color="neutral" variant="outline" class="tabular-nums">
          Netto {{ formatTimesheetMinutes(summaryMinutes.net) }} · Pause
          {{ formatTimesheetMinutes(summaryMinutes.pause) }}
        </UBadge>
        <template #actions>
          <UButton
            v-if="selectedDraftItems.length"
            size="sm"
            color="primary"
            variant="solid"
            class="rounded-full"
            :disabled="busy"
            @click="runManageBatch(selectedDraftItems, 'submit')"
          >
            Auswahl einreichen ({{ selectedDraftItems.length }})
          </UButton>
          <UButton
            v-if="canReview && selectedSubmittedItems.length"
            size="sm"
            color="primary"
            variant="solid"
            class="rounded-full"
            :disabled="busy"
            @click="runManageBatch(selectedSubmittedItems, 'approve')"
          >
            Auswahl freigeben ({{ selectedSubmittedItems.length }})
          </UButton>
          <UButton
            v-if="canReview && selectedSubmittedItems.length"
            size="sm"
            color="error"
            variant="solid"
            class="rounded-full"
            :disabled="busy"
            @click="openDecisionDialog(selectedSubmittedItems, 'reject')"
          >
            Auswahl ablehnen ({{ selectedSubmittedItems.length }})
          </UButton>
          <UButton
            v-if="canReview && selectedApprovedItems.length"
            size="sm"
            color="neutral"
            variant="outline"
            class="rounded-full"
            :disabled="busy"
            @click="openDecisionDialog(selectedApprovedItems, 'request_correction')"
          >
            Korrektur anfordern ({{ selectedApprovedItems.length }})
          </UButton>
        </template>
      </BulkSelectionBar>

      <AsyncState
        v-if="!sortedItems.length"
        state="empty"
        message="Keine Stundennachweise im gewählten Zeitraum."
      />
      <AsyncState
        v-else-if="!filteredItems.length"
        state="empty"
        message="Keine Stundennachweise entsprechen den aktuellen Filtern."
      />
      <UCard
        v-else
        :class="[portalCardClass({ accent: 'yellow' }), 'overflow-hidden rounded-2xl']"
        :ui="{ body: 'p-0' }"
      >
        <ul class="divide-y divide-hairline/80">
          <li
            v-for="item in filteredItems"
            :key="item.id"
            class="list-row-virtual flex flex-wrap items-start gap-3 p-4 text-sm wrap-anywhere"
          >
            <UCheckbox
              :model-value="selectedSet.has(item.id)"
              :disabled="busy"
              :aria-label="item.title + ' auswählen'"
              @update:model-value="toggleSelection(item.id, $event === true)"
            />
            <div class="min-w-0 flex-1 space-y-1">
              <div class="flex flex-wrap items-center gap-2">
                <strong class="font-semibold">{{ item.title }}</strong>
                <UBadge :color="stateColor(item.state)" variant="soft">{{
                  timesheetStateLabels[item.state]
                }}</UBadge>
              </div>
              <p class="text-xs text-muted-foreground tabular-nums">
                {{ item.lecturer_name }} · {{ formatDateTimeDe(item.starts_at, item.time_zone) }} –
                {{ formatDateTimeDe(item.ends_at, item.time_zone) }} · Pause {{ item.break_minutes }} Min. ·
                Netto {{ formatTimesheetMinutes(item.minutes) }}
              </p>
              <p v-if="item.note" class="whitespace-pre-line">{{ item.note }}</p>
              <p v-if="item.review_note" class="text-xs text-muted-foreground">
                Prüfvermerk: {{ item.review_note }}
              </p>
            </div>
            <div class="flex flex-wrap items-center gap-2">
              <UButton
                v-if="item.lecturer_id === actorId && (item.state === 'draft' || item.state === 'rejected')"
                size="sm"
                color="neutral"
                variant="outline"
                class="rounded-full"
                :disabled="busy"
                @click="openEditEntry(item)"
              >
                Bearbeiten
              </UButton>
              <UButton
                v-if="item.lecturer_id === actorId && item.state === 'draft'"
                size="sm"
                color="primary"
                variant="solid"
                class="rounded-full"
                :disabled="busy"
                @click="runManageBatch([item], 'submit')"
              >
                Einreichen
              </UButton>
              <template v-if="canReview && item.state === 'submitted'">
                <UButton
                  size="sm"
                  color="primary"
                  variant="solid"
                  class="rounded-full"
                  :disabled="busy"
                  @click="runManageBatch([item], 'approve')"
                >
                  Freigeben
                </UButton>
                <UButton
                  size="sm"
                  color="error"
                  variant="solid"
                  class="rounded-full"
                  :disabled="busy"
                  @click="openDecisionDialog([item], 'reject')"
                >
                  Ablehnen
                </UButton>
              </template>
              <UButton
                v-if="canReview && item.state === 'approved'"
                size="sm"
                color="neutral"
                variant="outline"
                class="rounded-full"
                :disabled="busy"
                @click="openDecisionDialog([item], 'request_correction')"
              >
                Korrektur anfordern
              </UButton>
              <UButton
                size="sm"
                color="neutral"
                variant="ghost"
                icon="i-lucide-history"
                class="rounded-full"
                @click="openHistory(item)"
              >
                Verlauf
              </UButton>
            </div>
          </li>
        </ul>
      </UCard>
    </template>

    <UModal
      :open="editorOpen"
      :title="editorVersion > 0 ? 'Stundennachweis bearbeiten' : 'Stundennachweis erfassen'"
      :description="editorSession?.title"
      :dismissible="!busy"
      :ui="{
        content: 'max-h-[min(92dvh,56rem)] w-[min(48rem,calc(100%-2rem))] max-w-none',
        body: 'min-h-0 flex-1 overflow-y-auto',
      }"
      @update:open="!busy && (editorOpen = $event)"
    >
      <template #body>
        <form class="space-y-3 text-sm" @submit.prevent="submitEditor">
          <label v-if="editorVersion === 0" class="grid gap-1 font-medium">
            Termin
            <USelect
              :model-value="toSelectValue(editorDraft.session_id)"
              :items="editableSessionItems"
              value-key="value"
              label-key="label"
              :disabled="busy"
              @update:model-value="onEditorSessionChange"
            />
          </label>
          <label class="grid gap-1 font-medium">
            Beginn ({{ editorZone }})
            <UInput v-model="editorDraft.starts_local" type="datetime-local" required :disabled="busy" />
          </label>
          <label class="grid gap-1 font-medium">
            Ende ({{ editorZone }})
            <UInput v-model="editorDraft.ends_local" type="datetime-local" required :disabled="busy" />
          </label>
          <label class="grid gap-1 font-medium">
            Pause (Minuten)
            <UInput
              :model-value="editorDraft.break_minutes"
              type="number"
              min="0"
              required
              :disabled="busy"
              @update:model-value="editorDraft.break_minutes = String($event ?? '')"
            />
          </label>
          <label class="grid gap-1 font-medium">
            Notiz
            <UTextarea v-model="editorDraft.note" maxlength="2000" :disabled="busy" />
          </label>
          <UAlert v-if="editorError" color="error" variant="soft" role="alert" :title="editorError" />
          <div class="flex flex-wrap gap-2 pt-2">
            <UButton type="submit" color="primary" variant="solid" class="rounded-full" :disabled="busy">
              Speichern
            </UButton>
            <UButton
              type="button"
              color="neutral"
              variant="outline"
              class="rounded-full"
              :disabled="busy"
              @click="editorOpen = false"
            >
              Abbrechen
            </UButton>
          </div>
        </form>
      </template>
    </UModal>

    <UModal
      :open="historyOpen"
      title="Verlauf Stundennachweis"
      :description="historyTarget?.title"
      :ui="{
        content: 'max-h-[min(92dvh,56rem)] w-[min(52rem,calc(100%-2rem))] max-w-none',
        body: 'min-h-0 flex-1 overflow-y-auto',
      }"
      @update:open="historyOpen = $event"
    >
      <template #body>
        <AsyncState v-if="historyLoading" state="loading" />
        <AsyncState
          v-else-if="historyError"
          :state="historyError"
          @retry="historyTarget && openHistory(historyTarget)"
        />
        <AsyncState v-else-if="!historyItems.length" state="empty" message="Keine Verlaufseinträge." />
        <ol v-else class="divide-y divide-hairline/80 text-sm">
          <li
            v-for="entry in historyItems"
            :key="entry.id"
            class="list-row-virtual space-y-2 py-3 wrap-anywhere"
          >
            <div class="flex flex-wrap items-center justify-between gap-2">
              <strong>{{ historyActionLabels[entry.action] ?? entry.action }}</strong>
              <span class="text-xs text-muted-foreground tabular-nums">
                {{ formatDateTimeDe(entry.created_at, historyTarget?.time_zone ?? timeZone) }}
              </span>
            </div>
            <JsonPreview v-if="entry.before_state" label="Vorher" :value="entry.before_state" />
            <JsonPreview label="Nachher" :value="entry.after_state" />
          </li>
        </ol>
      </template>
    </UModal>

    <UModal
      :open="decisionOpen"
      :title="decisionAction === 'request_correction' ? 'Korrektur anfordern' : 'Stundennachweise ablehnen'"
      :description="`${decisionTargets.length} ausgewählte Einträge`"
      :dismissible="!busy"
      @update:open="!busy && (decisionOpen = $event)"
    >
      <template #body>
        <div class="grid gap-3 text-sm">
          <label class="grid gap-1 font-medium">
            Begründung (mindestens 5 Zeichen)
            <UTextarea v-model="decisionReason" minlength="5" maxlength="1000" required :disabled="busy" />
          </label>
          <UAlert v-if="decisionError" color="error" variant="soft" role="alert" :title="decisionError" />
        </div>
      </template>
      <template #footer>
        <div class="flex flex-wrap justify-end gap-2">
          <UButton
            color="neutral"
            variant="outline"
            class="rounded-full"
            :disabled="busy"
            @click="decisionOpen = false"
          >
            Abbrechen
          </UButton>
          <UButton
            color="error"
            variant="solid"
            class="rounded-full"
            :disabled="busy || !decisionReasonValid"
            @click="confirmDecision"
          >
            {{ decisionAction === 'request_correction' ? 'Korrektur anfordern' : 'Ablehnen' }}
          </UButton>
        </div>
      </template>
    </UModal>
  </section>
</template>
