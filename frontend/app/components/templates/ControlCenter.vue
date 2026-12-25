<script setup lang="ts">
import { useToast } from '#imports'
import type { DropdownMenuItem } from '@nuxt/ui'
import { addDays, addMonths, addQuarters, format, startOfMonth, startOfQuarter } from 'date-fns'
import { validZone } from '../../../shared/courses/instants'
import { computed, defineAsyncComponent, onScopeDispose, ref, shallowRef, watch } from 'vue'
import { dateTime } from '../../../shared/courses/dates'
import { abortSignalAny } from '~/lib/abort-signal'
import { adminFailure, type AdminContext } from '~/lib/admin'
import {
  defaultPeriod,
  validPeriod,
  controlReport,
  confirmedFinance,
  queueGroups,
  type ControlCenter,
} from '~/lib/control'
import { downloadCsv } from '~/lib/csv-export'
import { saveBlob } from '~/lib/document-download'
import { getDateTimeFormatter } from '~/lib/format-cache'
import { toneAt } from '~/lib/tones'
import { exportForecast } from '~/lib/finance-forecast'
import { invoiceDate, money } from '~/lib/finance'
import {
  invalidatePortalQueriesForUser,
  peekPortalQuery,
  portalDomainKey,
  swrPortalQuery,
} from '~/lib/query-client'
import ExportButton from '~/components/atoms/ExportButton.vue'
import FinanceKpi from '~/components/atoms/FinanceKpi.vue'
import PageHeader from '~/components/atoms/PageHeader.vue'
import PortalDisclosure from '~/components/atoms/PortalDisclosure.vue'
import SearchField from '~/components/atoms/SearchField.vue'
import OperationsQueue from '~/components/molecules/OperationsQueue.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
const StartPlanning = defineAsyncComponent(() => import('./StartPlanning.vue'))
const TrainingIndicators = defineAsyncComponent(() => import('./TrainingIndicators.vue'))
const props = defineProps<{ ctx: AdminContext }>()

type SectionKey = 'operations' | 'training' | 'finance' | 'startPlanning'
type ControlPrefs = {
  sections: Record<SectionKey, boolean>
  onlyActiveSections?: boolean
  queues: Record<string, boolean>
}

const defaultSectionState: Record<SectionKey, boolean> = {
  operations: true,
  training: false,
  finance: true,
  startPlanning: true,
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

const initialPrefs = loadPrefs(props.ctx.session.user.id)
const hasSavedOnlyActive = ref(initialPrefs?.onlyActiveSections !== undefined)
const sectionOpen = ref<Record<SectionKey, boolean>>(initialPrefs?.sections ?? { ...defaultSectionState })
const queueOpen = ref<Record<string, boolean>>(initialPrefs?.queues ?? {})
const onlyActiveSections = ref(initialPrefs?.onlyActiveSections ?? false)

function persistPrefs() {
  savePrefs(props.ctx.session.user.id, {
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

const monthFormatter = getDateTimeFormatter('de-DE', {
  month: 'long',
  year: 'numeric',
  timeZone: 'UTC',
})
function formatMonth(value: string) {
  const key = value.slice(0, 7)
  const parsed = new Date(key + '-01T00:00:00Z')
  return Number.isNaN(parsed.getTime()) ? key : monthFormatter.format(parsed)
}
type PeriodPresetId = 'this-month' | 'next-30-days' | 'this-quarter'
const periodPresets: readonly { id: PeriodPresetId; label: string }[] = [
  { id: 'this-month', label: 'Dieser Monat' },
  { id: 'next-30-days', label: 'Nächste 30 Tage' },
  { id: 'this-quarter', label: 'Dieses Quartal' },
]
function presetRange(id: PeriodPresetId) {
  const safeZone = validZone(props.ctx.zone) ? props.ctx.zone : 'UTC'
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
function isPresetActive(id: PeriodPresetId) {
  const range = presetRange(id)
  return draft.value.from === range.from && draft.value.until === range.until
}
function applyPreset(id: PeriodPresetId) {
  if (exporting.value) return
  draft.value = presetRange(id)
  void refresh()
}
const has = (permission: string) => props.ctx.permissions.includes(permission)
const showTrainingSection = computed(() => has('courses.manage') || has('finance.gross.read'))
const showFinanceSection = computed(() => has('finance.manage'))
const showStartSection = computed(() => has('courses.manage'))

const visibleSectionKeys = computed<SectionKey[]>(() => [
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

const toast = useToast()
const draft = ref(defaultPeriod(props.ctx.zone)),
  period = shallowRef({ ...draft.value }),
  search = ref('')
const report = shallowRef<ControlCenter>(),
  finance = shallowRef<Awaited<ReturnType<typeof confirmedFinance>>>()
const financePeriodKey = ref('')
const startPlanCount = ref<number>()
const refreshTick = ref(0)
let hasRefreshedOnce = false
const error = ref<'unavailable' | 'denied'>(),
  financeError = ref(false),
  financeExportError = ref(''),
  refreshing = ref(false),
  exporting = ref(false)

const groups = computed(() => (report.value ? queueGroups(report.value, props.ctx.permissions) : []))
const openQueueCount = computed(() => groups.value.reduce((sum, group) => sum + group.items.length, 0))
const activeSections = computed(
  () =>
    groups.value.filter((group) => group.items.length > 0).length +
    ((report.value?.requests.length ?? 0) > 0 ? 1 : 0),
)
const requests = computed(() => {
  const query = search.value.trim().toLocaleLowerCase('de')
  const data = report.value
  if (!data) return []
  return data.requests
    .filter(
      (r) => !query || [r.title, r.organisation_name].some((v) => v.toLocaleLowerCase('de').includes(query)),
    )
    .map((item) => ({
      title: item.title,
      detail: item.organisation_name + ' · ' + dateTime(item.created_at, 'de', data.time_zone),
      to: item.job_id ? '/jobs/' + item.job_id : has('finance.gross.read') ? '/courses' : '',
    }))
})
const mappedGroups = computed(() => {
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

const exportMenuItems = computed<DropdownMenuItem[][]>(() => [
  [
    { label: 'CSV-Export', icon: 'i-lucide-download', disabled: !report.value, onSelect: exportOverviewCsv },
    {
      label: 'JSON-Export',
      icon: 'i-lucide-file-json',
      disabled: !report.value,
      onSelect: exportOverviewJson,
    },
  ],
  [{ label: 'Drucken', icon: 'i-lucide-printer', onSelect: printOverview }],
])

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
    toast.add({
      title: 'CSV-Export fehlgeschlagen',
      description: 'Der Export konnte nicht erstellt werden. Die Übersicht bleibt sichtbar.',
      color: 'error',
    })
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
    toast.add({
      title: 'JSON-Export fehlgeschlagen',
      description: 'Der Export konnte nicht erstellt werden. Die Übersicht bleibt sichtbar.',
      color: 'error',
    })
  }
}
function printOverview() {
  if (typeof window !== 'undefined') window.print()
}
let controller: AbortController | undefined
let financeController: AbortController | undefined
onScopeDispose(() => {
  controller?.abort()
  financeController?.abort()
})

const CONTROL_SWR_TTL_MS = 60_000

async function loadFinance(
  targetPeriod: { from: string; until: string },
  signal: AbortSignal,
  force = false,
) {
  if (!showFinanceSection.value) return
  const key = `${targetPeriod.from}:${targetPeriod.until}`
  const cacheKey = portalDomainKey(props.ctx.session.user.id, `control-center:finance:${key}`)
  if (force) invalidatePortalQueriesForUser(props.ctx.session.user.id, `control-center:finance:${key}`)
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
  const combined = abortSignalAny([current.signal, signal, props.ctx.signal])
  financeError.value = false
  financeExportError.value = ''
  try {
    const nextFinance = await swrPortalQuery(
      cacheKey,
      CONTROL_SWR_TTL_MS,
      (reqSignal) =>
        confirmedFinance({ ...props.ctx, signal: abortSignalAny([combined, reqSignal]) }, targetPeriod),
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
  const ctx = { ...props.ctx, signal: abortSignalAny([current.signal, props.ctx.signal]) }
  const nextPeriod = { ...draft.value }
  period.value = nextPeriod
  const periodKey = `${nextPeriod.from}:${nextPeriod.until}`
  const reportCacheKey = portalDomainKey(props.ctx.session.user.id, `control-center:report:${periodKey}`)
  if (force || hasRefreshedOnce) {
    refreshTick.value++
  }
  hasRefreshedOnce = true
  if (force) {
    invalidatePortalQueriesForUser(props.ctx.session.user.id, `control-center:report:${periodKey}`)
  } else {
    const cached = peekPortalQuery<ControlCenter>(reportCacheKey)
    if (cached) {
      report.value = cached
      if (!hasSavedOnlyActive.value) {
        const hasActive =
          cached.requests.length > 0 ||
          queueGroups(cached, props.ctx.permissions).some((g) => g.items.length > 0)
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
    if (ctx.signal.aborted) return
    report.value = nextReport
    if (!hasSavedOnlyActive.value) {
      const hasActive =
        nextReport.requests.length > 0 ||
        queueGroups(nextReport, props.ctx.permissions).some((g) => g.items.length > 0)
      onlyActiveSections.value = hasActive
    }
  }
  const reportTask = swrPortalQuery(
    reportCacheKey,
    CONTROL_SWR_TTL_MS,
    (reqSignal) => controlReport({ ...ctx, signal: abortSignalAny([ctx.signal, reqSignal]) }, nextPeriod),
    applyReport,
    ctx.signal,
  ).then(applyReport)
  const financeTask =
    showFinanceSection.value && sectionOpen.value.finance
      ? loadFinance(nextPeriod, ctx.signal, force)
      : Promise.resolve()
  const [reportResult] = await Promise.allSettled([reportTask, financeTask])
  if (reportResult.status === 'rejected' && !ctx.signal.aborted) {
    error.value = adminFailure(reportResult.reason)
  }
  if (controller === current) refreshing.value = false
}
async function download() {
  if (exporting.value || !controller) return
  exporting.value = true
  financeExportError.value = ''
  const signal = abortSignalAny([controller.signal, props.ctx.signal])
  try {
    const latest = await confirmedFinance({ ...props.ctx, signal }, period.value)
    signal.throwIfAborted()
    exportForecast(latest)
  } catch {
    if (!signal.aborted) {
      const offline = typeof navigator !== 'undefined' && !navigator.onLine
      const description = offline
        ? 'Keine Internetverbindung. Der CSV-Export konnte nicht erstellt werden.'
        : 'Der CSV-Export konnte nicht erstellt werden. Die Tabelle bleibt sichtbar.'
      financeExportError.value = description
      toast.add({
        title: 'CSV-Export fehlgeschlagen',
        description,
        color: 'error',
      })
    }
  } finally {
    exporting.value = false
  }
}
void refresh()
</script>
<template>
  <div class="space-y-5">
    <PageHeader
      accent="lilac"
      title="Leitstand"
      description="Tagesbetrieb, offene Anfragen und bestätigte Finanzwerte."
    >
      <template #actions>
        <UDropdownMenu :items="exportMenuItems" :content="{ align: 'end', sideOffset: 6 }">
          <UButton
            type="button"
            color="neutral"
            variant="outline"
            size="sm"
            icon="i-lucide-download"
            trailing-icon="i-lucide-chevron-down"
            class="rounded-full"
            aria-label="Export & Druck"
          >
            Exportieren / Drucken
          </UButton>
        </UDropdownMenu>
        <UButton to="/changes" color="neutral" variant="outline" class="rounded-full">
          Änderungsanträge
        </UButton>
        <UButton
          v-if="has('audit.read') || has('audit.activity.read')"
          to="/admin/audit"
          color="primary"
          variant="soft"
          class="rounded-full"
        >
          Aktivitätsprotokoll
        </UButton>
      </template>
    </PageHeader>
    <div class="flex flex-wrap items-end justify-between gap-3">
      <form class="flex flex-wrap items-end gap-3 text-sm" @submit.prevent="refresh(true)">
        <label class="grid gap-1 text-sm">Von<UInput v-model="draft.from" type="date" required /></label>
        <label class="grid gap-1 text-sm"
          >Bis (exklusiv)<UInput v-model="draft.until" type="date" required
        /></label>
        <UButton type="submit" class="rounded-full" :disabled="!validPeriod(draft) || exporting"
          >Aktualisieren</UButton
        >
      </form>
      <div class="flex flex-wrap items-center gap-2" role="group" aria-label="Schnellauswahl Zeitraum">
        <UButton
          v-for="preset in periodPresets"
          :key="preset.id"
          type="button"
          size="sm"
          class="rounded-full"
          :color="isPresetActive(preset.id) ? 'primary' : 'neutral'"
          :variant="isPresetActive(preset.id) ? 'soft' : 'outline'"
          :disabled="exporting"
          @click="applyPreset(preset.id)"
        >
          {{ preset.label }}
        </UButton>
      </div>
    </div>
    <UAlert
      v-if="!validPeriod(draft)"
      color="warning"
      variant="subtle"
      role="alert"
      description="Bitte einen Zeitraum von 1 bis 93 Tagen wählen."
    />
    <AsyncState v-if="error && !report" :state="error" @retry="refresh(true)" />
    <AsyncState v-else-if="!report" state="loading" variant="grid" :count="6" />
    <template v-else>
      <UAlert
        v-if="error"
        color="error"
        variant="subtle"
        role="alert"
        description="Aktualisierung fehlgeschlagen. Der zuletzt geladene Stand bleibt sichtbar."
      />
      <div class="flex flex-wrap items-center justify-between gap-3">
        <p class="text-sm text-muted">
          {{ invoiceDate(report.from) }} bis vor {{ invoiceDate(report.until) }} · {{ report.time_zone
          }}<span v-if="refreshing"> · Aktualisiere …</span>
        </p>
        <UButton
          type="button"
          size="sm"
          color="neutral"
          variant="outline"
          :icon="allSectionsOpen ? 'i-lucide-chevrons-down-up' : 'i-lucide-chevrons-up-down'"
          class="rounded-full"
          @click="toggleAllSections"
        >
          {{ allSectionsOpen ? 'Alle einklappen' : 'Alle ausklappen' }}
        </UButton>
      </div>
      <div class="grid gap-3 sm:grid-cols-2 xl:grid-cols-4" aria-label="Kennzahlenübersicht">
        <FinanceKpi tone="peach" label="Offene Anfragen" :value="String(report.requests.length)" />
        <FinanceKpi tone="mint" label="Offene Vorgänge" :value="String(openQueueCount)" />
        <FinanceKpi
          tone="blue"
          label="Gebuchte Finanzmonate"
          :value="
            showFinanceSection
              ? finance
                ? String(finance.months.length)
                : financeError
                  ? '–'
                  : sectionOpen.finance
                    ? '…'
                    : '–'
              : '–'
          "
        />
        <FinanceKpi
          tone="lilac"
          label="Aktive Rubriken"
          :value="String(activeSections)"
          :hint="`von ${groups.length + 1} Bereichen`"
        />
      </div>
      <PortalDisclosure
        v-model:open="sectionOpen.operations"
        class="rounded-2xl"
        trigger-class="rounded-2xl px-5 py-4"
        content-class="grid gap-4 p-5"
      >
        <template #summary>
          <div class="flex flex-wrap items-center gap-2">
            <h2 class="font-display text-lg font-semibold tracking-tight">Tagesgeschäft</h2>
            <UBadge color="info" variant="subtle" class="tabular-nums">{{
              openQueueCount + requests.length
            }}</UBadge>
            <UBadge color="neutral" variant="outline" class="tabular-nums">{{ activeSections }} aktiv</UBadge>
          </div>
        </template>
        <div class="flex flex-wrap items-center gap-3">
          <SearchField
            v-model="search"
            class="w-full sm:min-w-60 sm:flex-1"
            label="Tagesgeschäft durchsuchen"
            placeholder="Rubrik, Unternehmen, Titel oder Detail"
          />
          <UButton
            type="button"
            size="sm"
            class="rounded-full"
            :color="onlyActiveSections ? 'primary' : 'neutral'"
            :variant="onlyActiveSections ? 'soft' : 'outline'"
            :aria-pressed="onlyActiveSections"
            @click="toggleOnlyActive"
          >
            Nur aktive Rubriken
          </UButton>
        </div>
        <p v-if="!showRequestsSection && !filteredGroups.length" class="text-sm text-muted">
          Keine aktiven Rubriken für diesen Filter gefunden.
        </p>
        <div v-else class="grid gap-3 md:grid-cols-2 2xl:grid-cols-3">
          <OperationsQueue
            v-if="showRequestsSection"
            title="Unternehmensanfragen"
            accent="peach"
            :items="requests"
            :collapsible="true"
            :open="isQueueOpen('Unternehmensanfragen')"
            @update:open="setQueueOpen('Unternehmensanfragen', $event)"
          />
          <OperationsQueue
            v-for="{ group, accent } in filteredGroups"
            :key="group.title"
            v-bind="group"
            :accent="accent"
            :collapsible="true"
            :open="isQueueOpen(group.title)"
            @update:open="setQueueOpen(group.title, $event)"
          />
        </div>
        <div
          v-if="hiddenEmptyQueues.length"
          class="flex flex-wrap items-center gap-1.5 border-t border-hairline/70 pt-3 text-xs text-muted"
        >
          <span>Ohne Einträge ({{ hiddenEmptyQueues.length }}):</span>
          <UButton
            v-for="label in hiddenEmptyQueues"
            :key="label"
            type="button"
            color="neutral"
            variant="ghost"
            size="sm"
            class="min-h-6 rounded-full px-2 text-xs text-muted"
            @click="showAllSectionsFromPill"
          >
            {{ label }} (0)
          </UButton>
        </div>
      </PortalDisclosure>
    </template>
    <PortalDisclosure
      v-if="showTrainingSection"
      v-model:open="sectionOpen.training"
      class="rounded-2xl"
      trigger-class="rounded-2xl px-5 py-4"
      content-class="p-5"
    >
      <template #summary>
        <div class="flex flex-wrap items-center gap-2">
          <h2 class="font-display text-lg font-semibold tracking-tight">Trainingssteuerung</h2>
          <UBadge color="neutral" variant="outline">{{
            sectionOpen.training ? 'Geöffnet' : 'Minimiert'
          }}</UBadge>
        </div>
      </template>
      <TrainingIndicators
        v-if="sectionOpen.training"
        :period="period"
        :ctx="ctx"
        :embedded="true"
        :refresh-tick="refreshTick"
      />
    </PortalDisclosure>
    <PortalDisclosure
      v-if="showFinanceSection"
      v-model:open="sectionOpen.finance"
      class="rounded-2xl"
      trigger-class="rounded-2xl px-5 py-4"
      content-class="grid gap-3 p-5 text-sm"
    >
      <template #summary>
        <div class="flex flex-wrap items-center gap-2">
          <h2 class="font-display text-lg font-semibold tracking-tight">
            Bestätigte Aufträge &amp; Zahlungen
          </h2>
          <UBadge
            :color="financeError ? 'error' : finance ? 'success' : 'neutral'"
            :variant="financeError || finance ? 'subtle' : 'outline'"
            class="tabular-nums"
          >
            {{
              financeError
                ? 'Fehler'
                : finance
                  ? `${finance.months.length} Monate`
                  : sectionOpen.finance
                    ? 'Lädt …'
                    : 'Minimiert'
            }}
          </UBadge>
        </div>
      </template>
      <template v-if="sectionOpen.finance">
        <UAlert
          v-if="financeExportError"
          color="error"
          variant="subtle"
          role="alert"
          :description="financeExportError"
        />
        <div v-if="finance?.months.length" class="flex justify-end">
          <ExportButton format="csv" :disabled="exporting" :loading="exporting" @click="download"
            >CSV exportieren</ExportButton
          >
        </div>
        <AsyncState v-if="financeError" state="unavailable" @retry="refreshFinance" />
        <AsyncState v-else-if="!finance" state="loading" />
        <p v-else-if="!finance.months.length" class="text-muted">Keine Buchungen.</p>
        <template v-else
          ><div
            v-for="month in finance.months"
            :key="month.month + month.currency"
            class="grid gap-2 border-t border-hairline/80 pt-2 tabular-nums md:grid-cols-2 xl:grid-cols-5"
          >
            <strong>{{ formatMonth(month.month) }} · {{ month.currency }}</strong>
            <span>Honorare {{ money(month.accepted_lecturer_cost, month.currency) }}</span>
            <span>Zahlungen {{ money(month.lecturer_invoice_payments, month.currency) }}</span>
            <template v-if="finance.gross_authorized"
              ><span
                >Umsatz
                {{
                  month.accepted_gross_known !== null
                    ? money(month.accepted_gross_known, month.currency)
                    : 'unbekannt'
                }}
                {{ month.unknown_gross_claims ? '(' + month.unknown_gross_claims + ' offen)' : '' }}</span
              ><span
                >Marge
                {{
                  month.accepted_margin_known !== null
                    ? money(month.accepted_margin_known, month.currency)
                    : 'unbekannt'
                }}</span
              ></template
            >
          </div></template
        >
      </template>
    </PortalDisclosure>
    <PortalDisclosure
      v-if="showStartSection"
      v-model:open="sectionOpen.startPlanning"
      class="rounded-2xl"
      trigger-class="rounded-2xl px-5 py-4"
      content-class="p-5"
    >
      <template #summary>
        <div class="flex flex-wrap items-center gap-2">
          <h2 class="font-display text-lg font-semibold tracking-tight">Kursstart &amp; Zuständigkeiten</h2>
          <UBadge v-if="startPlanCount !== undefined" color="info" variant="subtle" class="tabular-nums">
            {{ startPlanCount }}
          </UBadge>
          <UBadge v-else color="neutral" variant="outline">{{
            sectionOpen.startPlanning ? 'Lädt …' : 'Minimiert'
          }}</UBadge>
        </div>
      </template>
      <StartPlanning
        v-if="sectionOpen.startPlanning"
        :ctx="ctx"
        :embedded="true"
        :refresh-tick="refreshTick"
        @loaded="startPlanCount = $event"
      />
    </PortalDisclosure>
  </div>
</template>
