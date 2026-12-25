<script setup lang="ts">
import { useToast } from '#imports'
import {
  defineAsyncComponent,
  ref,
  shallowRef,
  computed,
  onBeforeUnmount,
  onMounted,
  onUnmounted,
  watch,
} from 'vue'
import { useSelection } from '~/composables/useSelection'
import { type AdminContext, adminFailure } from '~/lib/admin'
import { downloadCsv } from '~/lib/csv-export'
import { saveBlob } from '~/lib/document-download'
import { invalidateDeletionDomain, isDeletableKind, type DeletableKind } from '~/lib/entity-removal'
import { deCollator } from '~/lib/format-cache'
import { fromSelectValue, selectItem, toSelectValue } from '~/lib/select-items'
import { portalCardClass } from '~/lib/tones'
import {
  kindNames,
  deletionStatus,
  deletionResources,
  resumeDeletionOperation,
  type Receipt,
  type ResourcePage,
} from '~/lib/admin-deletions'
import PortalToggleGroup, { type ToggleGroupChoice } from '~/components/atoms/PortalToggleGroup.vue'
import ExportButton from '~/components/atoms/ExportButton.vue'
import InfiniteSentinel from '~/components/atoms/InfiniteSentinel.vue'
import PageHeader from '~/components/atoms/PageHeader.vue'
import SearchField from '~/components/atoms/SearchField.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
const PermanentDeletionDialog = defineAsyncComponent(
  () => import('~/components/templates/PermanentDeletionDialog.vue'),
)
type DeletionTarget = { id: string; kind: DeletableKind; label: string }
type SearchSnapshot = {
  cursor?: string
  items: ResourcePage['items']
  next_cursor: string | null
}
const toast = useToast()
const selection = useSelection()
const shiftPressed = ref(false)
const removing = shallowRef<DeletionTarget>()
const queue = shallowRef<DeletionTarget[]>([])
const queueIndex = ref(0)
const { ctx } = defineProps<{ ctx: AdminContext }>()
const state = shallowRef<Awaited<ReturnType<typeof deletionStatus>>>()
const searchPages = shallowRef<SearchSnapshot[]>([])
const error = ref<'unavailable' | 'denied'>()
const searchError = ref(false)
const refreshBusy = ref(false)
const searchBusy = ref(false)
const autoLoadPaused = ref(false)
const resumingId = ref('')
const resumeFeedback = ref<{ tone: 'success' | 'destructive'; text: string }>()
const limit = ref(25)
const kind = ref('')
const query = ref('')
const logSearch = ref('')
const logStatus = ref<'all' | 'pending' | 'failed' | 'completed'>('all')
const logKind = ref('')
const copiedKey = ref('')
let copyTimer: ReturnType<typeof setTimeout> | undefined
onBeforeUnmount(() => clearTimeout(copyTimer))
let searchToken = 0
let advancingDelete = false
let deletedInQueue = 0

const hasPendingOperations = computed(() =>
  Boolean(state.value?.items.some((row) => row.status === 'pending')),
)
const labels = { pending: 'Ausstehend', failed: 'Fehlgeschlagen', completed: 'Abgeschlossen' }
const logStatusItems = computed<ToggleGroupChoice[]>(() => {
  const items = state.value?.items ?? []
  return [
    { value: 'all', label: `Alle (${items.length})` },
    { value: 'pending', label: `Ausstehend (${items.filter((r) => r.status === 'pending').length})` },
    { value: 'failed', label: `Fehlgeschlagen (${items.filter((r) => r.status === 'failed').length})` },
    { value: 'completed', label: `Abgeschlossen (${items.filter((r) => r.status === 'completed').length})` },
  ]
})
const logKinds = computed(() =>
  [...new Set((state.value?.items ?? []).map((row) => row.kind))].sort((a, b) =>
    deCollator.compare(kindNames[a] ?? a, kindNames[b] ?? b),
  ),
)
const filteredLog = computed(() => {
  const term = logSearch.value.trim().toLocaleLowerCase('de')
  return (state.value?.items ?? []).filter((row) => {
    if (logStatus.value !== 'all' && row.status !== logStatus.value) return false
    if (logKind.value && row.kind !== logKind.value) return false
    if (!term) return true
    return [row.operation_id, row.id, row.kind, kindNames[row.kind] ?? '', labels[row.status]].some((val) =>
      val.toLocaleLowerCase('de').includes(term),
    )
  })
})
const sortedKinds = computed(() =>
  [...(state.value?.kinds ?? [])].sort((a, b) => deCollator.compare(kindNames[a] ?? a, kindNames[b] ?? b)),
)
const logKindItems = computed(() => [
  selectItem('Alle Typen', ''),
  ...logKinds.value.map((key) => selectItem(kindNames[key] ?? key, key)),
])
const searchKindItems = computed(() => [
  selectItem('Datensatztyp auswählen', ''),
  ...sortedKinds.value.map((key) => selectItem(kindNames[key] ?? key, key)),
])
const log = computed(() => filteredLog.value.slice(0, limit.value))
const hasSearched = computed(() => searchPages.value.length > 0)
const searchItems = computed(() => {
  const seen = new Set<string>()
  const merged: ResourcePage['items'] = []
  for (const snapshot of searchPages.value) {
    for (const item of snapshot.items) {
      if (!seen.has(item.id)) {
        seen.add(item.id)
        merged.push(item)
      }
    }
  }
  return merged
})
const deletableItems = computed(() =>
  searchItems.value.filter((item) => Boolean(item.can_delete) && isDeletableKind(item.kind)),
)
const deletableIds = computed(() => deletableItems.value.map((item) => item.id))
const selectedIds = computed(() => selection.selected.value)
const selectedSet = computed(() => selection.selectedSet.value)
const selectedTargets = computed<DeletionTarget[]>(() =>
  deletableItems.value
    .filter((item) => selectedSet.value.has(item.id))
    .map((item) => ({ id: item.id, kind: item.kind as DeletableKind, label: item.label })),
)
const nextCursor = computed(() => searchPages.value.at(-1)?.next_cursor ?? null)

function onLogStatusChange(value: unknown) {
  if (value === 'all' || value === 'pending' || value === 'failed' || value === 'completed') {
    logStatus.value = value
    limit.value = 25
  }
}

watch([logSearch, logKind], () => {
  limit.value = 25
})

async function copyValue(key: string, value: string) {
  if (!value) return
  try {
    await navigator.clipboard.writeText(value)
    copiedKey.value = key
    clearTimeout(copyTimer)
    copyTimer = setTimeout(() => {
      if (copiedKey.value === key) copiedKey.value = ''
    }, 2000)
  } catch {
    copiedKey.value = ''
  }
}

function clearSelection() {
  selection.clear()
}

function toggleSelection(id: string, checked: boolean) {
  const withShift = shiftPressed.value
  shiftPressed.value = false
  selection.toggle(id, { checked, shiftKey: withShift, orderedIds: deletableIds.value })
}

function selectAllDeletable() {
  selection.setAll(deletableIds.value)
}

function clearSearch() {
  searchToken++
  searchPages.value = []
  selection.clear()
  searchError.value = false
  autoLoadPaused.value = false
}

watch([kind, query], () => {
  clearSearch()
})

function exportLogCsv() {
  const items = filteredLog.value
  if (!items.length) return
  downloadCsv(
    'luminovia-loeschvorgaenge.csv',
    ['Vorgangs-ID', 'Datensatztyp', 'Technischer Typ', 'Datensatz-ID', 'Status'],
    items.map((row) => [
      row.operation_id,
      kindNames[row.kind] ?? row.kind,
      row.kind,
      row.id,
      labels[row.status],
    ]),
  )
}

function exportLogJson() {
  const items = filteredLog.value
  if (!items.length) return
  saveBlob(
    new Blob(
      [
        JSON.stringify(
          {
            exported_at: new Date().toISOString(),
            count: items.length,
            operations: items,
          },
          null,
          2,
        ),
      ],
      { type: 'application/json' },
    ),
    'luminovia-loeschvorgaenge.json',
  )
}

function exportSearchCsv() {
  const targets = selectedIds.value.length
    ? searchItems.value.filter((item) => selectedSet.value.has(item.id))
    : searchItems.value
  if (!targets.length) return
  downloadCsv(
    'luminovia-loeschkandidaten.csv',
    ['Bezeichnung', 'Typ', 'Eigentümer', 'Datensatz-ID', 'Löschbar'],
    targets.map((item) => [
      item.label,
      kindNames[item.kind] ?? item.kind,
      item.owner_label,
      item.id,
      item.can_delete ? 'Ja' : 'Nein',
    ]),
  )
}

function exportSearchJson() {
  const targets = selectedIds.value.length
    ? searchItems.value.filter((item) => selectedSet.value.has(item.id))
    : searchItems.value
  if (!targets.length) return
  saveBlob(
    new Blob(
      [
        JSON.stringify(
          {
            exported_at: new Date().toISOString(),
            count: targets.length,
            items: targets,
          },
          null,
          2,
        ),
      ],
      { type: 'application/json' },
    ),
    'luminovia-loeschkandidaten.json',
  )
}

async function refresh() {
  if (refreshBusy.value || ctx.signal.aborted) return
  refreshBusy.value = true
  error.value = undefined
  try {
    if (!navigator.onLine) throw new Error('offline')
    const next = await deletionStatus(ctx)
    if (ctx.signal.aborted) return
    state.value = next
    if (kind.value && !next.kinds.includes(kind.value)) kind.value = ''
  } catch (cause) {
    if (!ctx.signal.aborted) {
      const kindError = adminFailure(cause)
      if (kindError === 'denied' || !state.value) fail(cause)
      else error.value = kindError
    }
  } finally {
    refreshBusy.value = false
  }
}
function fail(cause: unknown) {
  state.value = undefined
  queue.value = []
  removing.value = undefined
  clearSearch()
  error.value = adminFailure(cause)
}
function startQueue() {
  if (!selectedTargets.value.length) return
  advancingDelete = false
  deletedInQueue = 0
  queue.value = [...selectedTargets.value]
  queueIndex.value = 0
  removing.value = queue.value[0]
}
function stopQueue() {
  const finished = deletedInQueue
  const hadDeleted = finished > 0
  queue.value = []
  queueIndex.value = 0
  removing.value = undefined
  deletedInQueue = 0
  advancingDelete = false
  if (hadDeleted) {
    toast.add({
      title: 'Löschwarteschlange abgeschlossen',
      description: `${finished} Datensatz/Datensätze endgültig gelöscht.`,
      color: 'success',
    })
    clearSearch()
    void refresh()
  }
}
function skipQueueItem() {
  if (!queue.value.length) return
  advancingDelete = true
  const nextIndex = queueIndex.value + 1
  if (nextIndex < queue.value.length) {
    queueIndex.value = nextIndex
    removing.value = queue.value[nextIndex]
  } else {
    stopQueue()
  }
}
function done() {
  const finished = removing.value
  if (finished) {
    invalidateDeletionDomain(finished.kind)
    selection.toggle(finished.id, false)
    searchPages.value = searchPages.value.map((snapshot) => ({
      ...snapshot,
      items: snapshot.items.filter((item) => item.id !== finished.id),
    }))
  }
  if (queue.value.length) {
    deletedInQueue++
    advancingDelete = true
    const nextIndex = queueIndex.value + 1
    if (nextIndex < queue.value.length) {
      queueIndex.value = nextIndex
      removing.value = queue.value[nextIndex]
      void refresh()
      return
    }
    stopQueue()
    return
  }
  removing.value = undefined
  void refresh()
}
function onDialogOpen(value: boolean) {
  if (!value) {
    if (advancingDelete) {
      advancingDelete = false
      return
    }
    if (queue.value.length) {
      stopQueue()
    } else {
      removing.value = undefined
    }
  }
}
async function search(cursor?: string) {
  if (!kind.value || searchBusy.value || ctx.signal.aborted) return
  const append = cursor !== undefined
  const token = append ? searchToken : ++searchToken
  searchBusy.value = true
  searchError.value = false
  if (!append) {
    searchPages.value = []
    selection.clear()
    autoLoadPaused.value = false
  }
  try {
    const result = await deletionResources(ctx, kind.value, query.value, cursor)
    if (ctx.signal.aborted || token !== searchToken) return
    const snapshot: SearchSnapshot = {
      cursor,
      items: result.items,
      next_cursor: result.next_cursor,
    }
    searchPages.value = append ? [...searchPages.value, snapshot] : [snapshot]
    autoLoadPaused.value = false
  } catch (cause) {
    if (ctx.signal.aborted || token !== searchToken) return
    const kindError = adminFailure(cause)
    if (kindError === 'denied') fail(cause)
    else if (append) searchError.value = true
    else fail(cause)
  } finally {
    if (token === searchToken) searchBusy.value = false
  }
}
function previousSearchPage() {
  if (searchBusy.value || searchPages.value.length <= 1) return
  searchPages.value = searchPages.value.slice(0, -1)
  selection.setAll(selection.selected.value.filter((id) => deletableIds.value.includes(id)))
  searchError.value = false
  autoLoadPaused.value = true
}
function resetSearchToFirst() {
  if (searchBusy.value || searchPages.value.length <= 1) return
  searchPages.value = searchPages.value.slice(0, 1)
  selection.setAll(selection.selected.value.filter((id) => deletableIds.value.includes(id)))
  searchError.value = false
  autoLoadPaused.value = true
}
function resumeAutoLoad() {
  if (!nextCursor.value || searchBusy.value) return
  autoLoadPaused.value = false
  void search(nextCursor.value)
}
let timer: ReturnType<typeof setInterval> | undefined
function stopPolling() {
  if (timer) {
    clearInterval(timer)
    timer = undefined
  }
}
function syncPolling() {
  if (hasPendingOperations.value && !ctx.signal.aborted) {
    if (!timer) timer = setInterval(poll, 30000)
  } else {
    stopPolling()
  }
}
function poll() {
  if (
    hasPendingOperations.value &&
    document.visibilityState === 'visible' &&
    !searchBusy.value &&
    !removing.value &&
    !resumingId.value
  )
    void refresh()
}
async function resumeOperation(row: Receipt) {
  if (resumingId.value || ctx.signal.aborted || row.status === 'completed' || !isDeletableKind(row.kind))
    return
  resumingId.value = row.operation_id
  resumeFeedback.value = undefined
  try {
    const result = await resumeDeletionOperation(ctx, row)
    if (ctx.signal.aborted) return
    const text =
      result.status === 'completed'
        ? 'Löschvorgang abgeschlossen.'
        : result.status === 'pending'
          ? 'Löschvorgang wird fortgesetzt.'
          : 'Löschvorgang erneut angestoßen (Status: fehlgeschlagen).'
    resumeFeedback.value = { tone: 'success', text }
    if (result.status === 'completed') invalidateDeletionDomain(row.kind)
    toast.add({
      title: result.status === 'completed' ? 'Löschvorgang abgeschlossen' : 'Löschvorgang aktualisiert',
      description: text,
      color: result.status === 'failed' ? 'warning' : 'success',
    })
    await refresh()
  } catch (cause) {
    if (ctx.signal.aborted) return
    const text =
      adminFailure(cause) === 'denied'
        ? 'Keine Berechtigung zum Fortsetzen dieses Löschvorgangs.'
        : 'Löschvorgang konnte nicht fortgesetzt werden. Bitte erneut prüfen.'
    resumeFeedback.value = { tone: 'destructive', text }
    toast.add({ title: 'Fortsetzen fehlgeschlagen', description: text, color: 'error' })
  } finally {
    if (!ctx.signal.aborted) resumingId.value = ''
  }
}
watch(hasPendingOperations, () => syncPolling())
onMounted(() => {
  void refresh()
  document.addEventListener('visibilitychange', poll)
})
onUnmounted(() => {
  stopPolling()
  document.removeEventListener('visibilitychange', poll)
})
</script>
<template>
  <section class="grid min-w-0 gap-4">
    <PageHeader
      :level="2"
      accent="pink"
      compact
      title="Löschvorgänge"
      description="Status der Löschvorgänge einsehen. Endgültige Löschungen starten erst nach Auswahl eines Datensatzes und werden vor der Ausführung geprüft."
    />
    <UAlert
      v-if="resumeFeedback"
      :color="resumeFeedback.tone === 'destructive' ? 'error' : resumeFeedback.tone"
      variant="subtle"
      :role="resumeFeedback.tone === 'destructive' ? 'alert' : 'status'"
      :description="resumeFeedback.text"
    />
    <AsyncState v-if="!state" :state="error ?? 'loading'" variant="rows" @retry="refresh" />
    <template v-else>
      <UAlert v-if="error" color="error" variant="subtle" role="alert">
        <template #description>
          <div class="flex flex-wrap items-center justify-between gap-2">
            <span
              >Status konnte nicht aktualisiert werden. Vorheriger Stand und Warteschlange bleiben
              erhalten.</span
            >
            <UButton
              type="button"
              size="sm"
              color="neutral"
              variant="outline"
              class="rounded-full"
              :disabled="refreshBusy"
              @click="refresh"
            >
              Erneut versuchen
            </UButton>
          </div>
        </template>
      </UAlert>
      <UCard :class="portalCardClass({ accent: 'pink' })" :ui="{ body: 'grid min-w-0 gap-3 p-4' }">
        <div class="flex flex-wrap items-center justify-between gap-2">
          <h3 class="font-display text-lg font-semibold tabular-nums">
            Vorgänge ({{ filteredLog.length }}
            <template v-if="filteredLog.length !== state.items.length"> / {{ state.items.length }}</template>)
          </h3>
          <div class="flex flex-wrap gap-2">
            <ExportButton format="csv" :disabled="!filteredLog.length" @click="exportLogCsv">
              CSV exportieren
            </ExportButton>
            <ExportButton format="json" :disabled="!filteredLog.length" @click="exportLogJson">
              JSON exportieren
            </ExportButton>
            <UButton
              type="button"
              color="neutral"
              variant="outline"
              class="rounded-full"
              :disabled="refreshBusy"
              @click="refresh"
              >Aktualisieren</UButton
            >
          </div>
        </div>
        <div v-if="state.items.length" class="flex flex-wrap items-center gap-2">
          <SearchField
            v-model="logSearch"
            class="w-full sm:min-w-52 sm:flex-1"
            label="Vorgänge durchsuchen"
            placeholder="Vorgangs-ID, Datensatz-ID oder Typ"
          />
          <USelect
            :model-value="toSelectValue(logKind)"
            :items="logKindItems"
            value-key="value"
            label-key="label"
            class="w-full sm:w-48"
            aria-label="Vorgangs-Datensatztyp filtern"
            @update:model-value="logKind = fromSelectValue($event)"
          />
          <PortalToggleGroup
            :model-value="logStatus"
            :items="logStatusItems"
            label="Vorgangsstatus filtern"
            @update:model-value="onLogStatusChange"
          />
        </div>
        <p v-if="!log.length" class="text-sm text-muted">Keine Vorgänge gemeldet.</p>
        <ul v-else class="divide-y divide-hairline/80">
          <li
            v-for="row in log"
            :key="row.operation_id"
            class="list-row-virtual grid min-w-0 gap-1 py-3 text-sm wrap-anywhere"
          >
            <div class="flex flex-wrap items-center justify-between gap-2">
              <strong>{{ kindNames[row.kind] ?? row.kind }} · {{ labels[row.status] }}</strong>
              <UButton
                v-if="row.status !== 'completed' && isDeletableKind(row.kind)"
                type="button"
                color="neutral"
                variant="outline"
                size="sm"
                class="rounded-full"
                :disabled="Boolean(resumingId) || refreshBusy"
                @click="resumeOperation(row)"
              >
                {{ resumingId === row.operation_id ? 'Wird fortgesetzt …' : 'Fortsetzen' }}
              </UButton>
            </div>
            <div class="flex flex-wrap items-center gap-1.5 text-muted tabular-nums">
              <span>Vorgang {{ row.operation_id }}</span>
              <UButton
                type="button"
                size="sm"
                square
                color="neutral"
                variant="ghost"
                class="size-9 min-h-0 rounded-full"
                :icon="copiedKey === 'op:' + row.operation_id ? 'i-lucide-check' : 'i-lucide-copy'"
                aria-label="Vorgangs-ID kopieren"
                @click="copyValue('op:' + row.operation_id, row.operation_id)"
              />
            </div>
            <div class="flex flex-wrap items-center gap-1.5 text-muted tabular-nums">
              <span>Datensatz {{ row.id }}</span>
              <UButton
                type="button"
                size="sm"
                square
                color="neutral"
                variant="ghost"
                class="size-9 min-h-0 rounded-full"
                :icon="copiedKey === 'rec:' + row.operation_id ? 'i-lucide-check' : 'i-lucide-copy'"
                aria-label="Datensatz-ID kopieren"
                @click="copyValue('rec:' + row.operation_id, row.id)"
              />
            </div>
          </li>
        </ul>
        <template v-if="limit < filteredLog.length">
          <p class="text-xs text-muted tabular-nums">
            {{ log.length }} von {{ filteredLog.length }} Vorgängen angezeigt
          </p>
          <InfiniteSentinel :key="limit" @visible="limit += 25" />
        </template>
      </UCard>
      <UCard
        v-if="state.kinds.length"
        :class="portalCardClass({ accent: 'lilac' })"
        :ui="{ body: 'grid min-w-0 gap-3 p-4' }"
      >
        <h3 class="font-display text-lg font-semibold">Datensätze prüfen</h3>
        <form class="grid gap-3 md:grid-cols-[1fr_1fr_auto]" @submit.prevent="search()">
          <USelect
            :model-value="toSelectValue(kind)"
            :items="searchKindItems"
            value-key="value"
            label-key="label"
            class="w-full"
            aria-label="Datensatztyp"
            required
            :disabled="searchBusy"
            @update:model-value="kind = fromSelectValue($event)"
          />
          <SearchField
            v-model="query"
            label="Datensätze durchsuchen"
            placeholder="Suchbegriff"
            maxlength="120"
            :disabled="searchBusy"
          />
          <UButton
            type="submit"
            color="neutral"
            variant="outline"
            class="rounded-full"
            :disabled="searchBusy || !kind"
            >Suchen</UButton
          >
        </form>
        <p v-if="searchBusy && !hasSearched" class="text-sm text-muted">Suche läuft…</p>
        <template v-if="hasSearched">
          <div class="flex flex-wrap items-center justify-between gap-2 text-xs text-muted tabular-nums">
            <span>
              {{ searchItems.length }} Treffer geladen
              <template v-if="searchPages.length > 1"> · Abschnitt {{ searchPages.length }}</template>
            </span>
            <div class="flex flex-wrap items-center gap-2">
              <ExportButton
                v-if="searchItems.length"
                format="csv"
                :disabled="searchBusy"
                @click="exportSearchCsv"
              >
                CSV exportieren{{ selectedIds.length ? ` (${selectedIds.length})` : '' }}
              </ExportButton>
              <ExportButton
                v-if="searchItems.length"
                format="json"
                :disabled="searchBusy"
                @click="exportSearchJson"
              >
                JSON exportieren{{ selectedIds.length ? ` (${selectedIds.length})` : '' }}
              </ExportButton>
              <template v-if="searchPages.length > 1">
                <UButton
                  type="button"
                  color="neutral"
                  variant="outline"
                  size="sm"
                  class="rounded-full"
                  :disabled="searchBusy"
                  @click="previousSearchPage"
                  >Vorherige Seite</UButton
                >
                <UButton
                  v-if="searchPages.length > 2"
                  type="button"
                  color="neutral"
                  variant="ghost"
                  size="sm"
                  class="rounded-full"
                  :disabled="searchBusy"
                  @click="resetSearchToFirst"
                  >Zum Anfang</UButton
                >
              </template>
            </div>
          </div>
          <div
            v-if="deletableItems.length"
            class="flex flex-wrap items-center gap-2 rounded-xl border border-hairline/80 bg-surface-muted/40 p-3 text-sm"
          >
            <UBadge color="neutral" variant="outline" class="tabular-nums"
              >{{ selectedTargets.length }} ausgewählt</UBadge
            >
            <UButton
              type="button"
              color="neutral"
              variant="outline"
              size="sm"
              class="rounded-full"
              :disabled="searchBusy"
              @click="selectAllDeletable"
            >
              Alle auswählbaren auswählen ({{ deletableItems.length }})
            </UButton>
            <UButton
              v-if="selectedTargets.length"
              type="button"
              color="neutral"
              variant="ghost"
              size="sm"
              class="rounded-full"
              @click="clearSelection"
            >
              Auswahl aufheben
            </UButton>
            <UButton
              v-if="selectedTargets.length"
              type="button"
              color="error"
              variant="solid"
              size="sm"
              class="rounded-full"
              @click="startQueue"
            >
              Auswahl schrittweise löschen ({{ selectedTargets.length }})
            </UButton>
          </div>
          <UAlert v-if="queue.length" color="info" variant="subtle" role="status">
            <template #description>
              <div class="flex flex-wrap items-center justify-between gap-2">
                <span class="tabular-nums">
                  Warteschlange: Eintrag {{ queueIndex + 1 }} von {{ queue.length }}
                </span>
                <div class="flex flex-wrap gap-2">
                  <UButton
                    type="button"
                    color="neutral"
                    variant="outline"
                    size="sm"
                    class="rounded-full"
                    @click="skipQueueItem"
                    >Überspringen</UButton
                  >
                  <UButton
                    type="button"
                    color="neutral"
                    variant="ghost"
                    size="sm"
                    class="rounded-full"
                    @click="stopQueue"
                  >
                    Warteschlange beenden
                  </UButton>
                </div>
              </div>
            </template>
          </UAlert>
          <p v-if="!searchItems.length" class="text-sm text-muted">Keine Treffer.</p>
          <ul v-else class="divide-y divide-hairline/80">
            <li
              v-for="item in searchItems"
              :key="item.id"
              class="list-row-virtual flex min-w-0 flex-wrap items-start gap-3 py-2 text-sm wrap-anywhere"
            >
              <div
                v-if="item.can_delete && isDeletableKind(item.kind)"
                class="shrink-0"
                @pointerdown.capture="shiftPressed = $event.shiftKey"
              >
                <UCheckbox
                  :model-value="selectedSet.has(item.id)"
                  :aria-label="item.label + ' für Warteschlange auswählen'"
                  @update:model-value="toggleSelection(item.id, $event === true)"
                />
              </div>
              <div class="grid min-w-0 flex-1 gap-1">
                <strong>{{ item.label }}</strong>
                <div class="flex flex-wrap items-center gap-1.5 text-muted tabular-nums">
                  <span>{{ item.owner_label }} {{ item.id }}</span>
                  <UButton
                    type="button"
                    size="sm"
                    square
                    color="neutral"
                    variant="ghost"
                    class="size-9 min-h-0 rounded-full"
                    :icon="copiedKey === 'item:' + item.id ? 'i-lucide-check' : 'i-lucide-copy'"
                    aria-label="Datensatz-ID kopieren"
                    @click="copyValue('item:' + item.id, item.id)"
                  />
                </div>
                <UButton
                  v-if="item.can_delete && isDeletableKind(item.kind)"
                  type="button"
                  color="neutral"
                  variant="outline"
                  size="sm"
                  class="justify-self-start rounded-full text-danger"
                  @click="
                    ((queue = []),
                    (removing = { id: item.id, kind: item.kind as DeletableKind, label: item.label }))
                  "
                  >Endgültig löschen</UButton
                >
              </div>
            </li>
          </ul>
          <UAlert v-if="searchError" color="error" variant="subtle" role="alert">
            <template #description>
              <div class="flex flex-wrap items-center justify-between gap-2">
                <span>Weitere Treffer konnten nicht geladen werden.</span>
                <UButton
                  v-if="nextCursor"
                  type="button"
                  size="sm"
                  color="neutral"
                  variant="outline"
                  class="rounded-full"
                  :disabled="searchBusy"
                  @click="search(nextCursor)"
                  >Erneut versuchen</UButton
                >
              </div>
            </template>
          </UAlert>
          <p v-else-if="searchBusy" class="text-xs text-muted">Weitere Datensätze werden geladen…</p>
          <UButton
            v-else-if="autoLoadPaused && nextCursor"
            type="button"
            color="neutral"
            variant="outline"
            size="sm"
            class="justify-self-start rounded-full"
            @click="resumeAutoLoad"
            >Weiter laden</UButton
          >
          <InfiniteSentinel v-else-if="nextCursor" :key="nextCursor" @visible="search(nextCursor)" />
        </template>
      </UCard>
    </template>
    <PermanentDeletionDialog
      v-if="removing"
      :key="removing.id"
      :open="!!removing"
      :ctx="ctx"
      :kind="removing.kind"
      :target-id="removing.id"
      :target-label="
        queue.length > 1 ? `${queueIndex + 1} / ${queue.length}: ${removing.label}` : removing.label
      "
      :can-skip="queue.length > 1"
      @update:open="onDialogOpen"
      @skip="skipQueueItem"
      @deleted="done"
    />
  </section>
</template>
