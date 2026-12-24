<script setup lang="ts">
import { defineAsyncComponent, ref, shallowRef, computed, onMounted, onUnmounted, watch } from 'vue'
import { type AdminContext, adminFailure } from '~/lib/admin'
import { downloadCsv } from '~/lib/csv-export'
import { isDeletableKind, type DeletableKind } from '~/lib/entity-removal'
import { deCollator } from '~/lib/format-cache'
import { kindNames, deletionStatus, deletionResources, type ResourcePage } from '~/lib/admin-deletions'
import Alert from '~/components/ui/Alert.vue'
import Badge from '~/components/ui/Badge.vue'
import Button from '~/components/ui/Button.vue'
import Card from '~/components/ui/Card.vue'
import Checkbox from '~/components/ui/Checkbox.vue'
import Select from '~/components/ui/Select.vue'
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
const removing = shallowRef<DeletionTarget>()
const queue = shallowRef<DeletionTarget[]>([])
const queueIndex = ref(0)
const selectedIds = shallowRef<string[]>([])
const { ctx } = defineProps<{ ctx: AdminContext }>()
const state = shallowRef<Awaited<ReturnType<typeof deletionStatus>>>()
const searchPages = shallowRef<SearchSnapshot[]>([])
const error = ref<'unavailable' | 'denied'>()
const searchError = ref(false)
const refreshBusy = ref(false)
const searchBusy = ref(false)
const autoLoadPaused = ref(false)
const limit = ref(25)
const kind = ref('')
const query = ref('')
let searchToken = 0
let advancingDelete = false
let deletedInQueue = 0

const labels = { pending: 'Ausstehend', failed: 'Fehlgeschlagen', completed: 'Abgeschlossen' }
const sortedKinds = computed(() =>
  [...(state.value?.kinds ?? [])].sort((a, b) => deCollator.compare(kindNames[a] ?? a, kindNames[b] ?? b)),
)
const log = computed(() => state.value?.items.slice(0, limit.value) ?? [])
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
const selectedSet = computed(() => new Set(selectedIds.value))
const selectedTargets = computed<DeletionTarget[]>(() =>
  deletableItems.value
    .filter((item) => selectedSet.value.has(item.id))
    .map((item) => ({ id: item.id, kind: item.kind as DeletableKind, label: item.label })),
)
const nextCursor = computed(() => searchPages.value.at(-1)?.next_cursor ?? null)

function clearSelection() {
  selectedIds.value = []
}

function toggleSelection(id: string, checked: boolean) {
  const next = new Set(selectedIds.value)
  if (checked) next.add(id)
  else next.delete(id)
  selectedIds.value = [...next]
}

function selectAllDeletable() {
  selectedIds.value = deletableItems.value.map((item) => item.id)
}

function clearSearch() {
  searchToken++
  searchPages.value = []
  selectedIds.value = []
  searchError.value = false
  autoLoadPaused.value = false
}

watch([kind, query], () => {
  clearSearch()
})

function exportLogCsv() {
  const items = state.value?.items ?? []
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
    if (!ctx.signal.aborted) fail(cause)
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
  const hadDeleted = deletedInQueue > 0
  queue.value = []
  queueIndex.value = 0
  removing.value = undefined
  deletedInQueue = 0
  advancingDelete = false
  if (hadDeleted) {
    clearSearch()
    void refresh()
  }
}
function skipQueueItem() {
  if (!queue.value.length) return
  advancingDelete = false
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
    selectedIds.value = selectedIds.value.filter((id) => id !== finished.id)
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
  clearSearch()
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
    selectedIds.value = []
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
  selectedIds.value = selectedIds.value.filter((id) => deletableItems.value.some((item) => item.id === id))
  searchError.value = false
  autoLoadPaused.value = true
}
function resetSearchToFirst() {
  if (searchBusy.value || searchPages.value.length <= 1) return
  searchPages.value = searchPages.value.slice(0, 1)
  selectedIds.value = selectedIds.value.filter((id) => deletableItems.value.some((item) => item.id === id))
  searchError.value = false
  autoLoadPaused.value = true
}
function resumeAutoLoad() {
  if (!nextCursor.value || searchBusy.value) return
  autoLoadPaused.value = false
  void search(nextCursor.value)
}
let timer: ReturnType<typeof setInterval>
function poll() {
  if (document.visibilityState === 'visible' && !searchBusy.value && !removing.value) void refresh()
}
onMounted(() => {
  void refresh()
  timer = setInterval(poll, 30000)
  document.addEventListener('visibilitychange', poll)
})
onUnmounted(() => {
  clearInterval(timer)
  document.removeEventListener('visibilitychange', poll)
})
</script>
<template>
  <section class="grid min-w-0 gap-4">
    <PageHeader
      :level="2"
      accent="pink"
      title="Löschvorgänge"
      description="Status der Löschvorgänge einsehen. Endgültige Löschungen starten erst nach Auswahl eines Datensatzes und werden vor der Ausführung geprüft."
    />
    <AsyncState v-if="!state" :state="error ?? 'loading'" @retry="refresh" />
    <template v-else>
      <Card accent="pink" class="grid min-w-0 gap-3 rounded-2xl p-4">
        <div class="flex flex-wrap items-center justify-between gap-2">
          <h3 class="font-display text-lg font-semibold tabular-nums">Vorgänge ({{ state.items.length }})</h3>
          <div class="flex flex-wrap gap-2">
            <ExportButton format="csv" :disabled="!state.items.length" @click="exportLogCsv">
              CSV exportieren
            </ExportButton>
            <Button variant="outline" shape="pill" :disabled="refreshBusy" @click="refresh"
              >Aktualisieren</Button
            >
          </div>
        </div>
        <p v-if="!log.length" class="text-sm text-muted-foreground">Keine Vorgänge gemeldet.</p>
        <ul v-else class="divide-y divide-hairline/80">
          <li
            v-for="row in log"
            :key="row.operation_id"
            class="list-row-virtual grid min-w-0 gap-1 py-3 text-sm wrap-anywhere"
          >
            <strong>{{ kindNames[row.kind] ?? row.kind }} · {{ labels[row.status] }}</strong>
            <span class="text-muted-foreground tabular-nums">Vorgang {{ row.operation_id }}</span>
            <span class="text-muted-foreground tabular-nums">Datensatz {{ row.id }}</span>
          </li>
        </ul>
        <template v-if="limit < state.items.length">
          <p class="text-xs text-muted-foreground tabular-nums">
            {{ log.length }} von {{ state.items.length }} Vorgängen angezeigt
          </p>
          <InfiniteSentinel :key="limit" @visible="limit += 25" />
        </template>
      </Card>
      <Card v-if="state.kinds.length" accent="lilac" class="grid min-w-0 gap-3 rounded-2xl p-4">
        <h3 class="font-display text-lg font-semibold">Datensätze prüfen</h3>
        <form class="grid gap-3 md:grid-cols-[1fr_1fr_auto]" @submit.prevent="search()">
          <Select v-model="kind" aria-label="Datensatztyp" required :disabled="searchBusy">
            <option value="">Datensatztyp auswählen</option>
            <option v-for="key in sortedKinds" :key="key" :value="key">{{ kindNames[key] ?? key }}</option>
          </Select>
          <SearchField
            v-model="query"
            label="Datensätze durchsuchen"
            placeholder="Suchbegriff"
            maxlength="120"
            :disabled="searchBusy"
          />
          <Button type="submit" variant="outline" shape="pill" :disabled="searchBusy || !kind">Suchen</Button>
        </form>
        <p v-if="searchBusy && !hasSearched" class="text-sm text-muted-foreground">Suche läuft…</p>
        <template v-if="hasSearched">
          <div
            class="flex flex-wrap items-center justify-between gap-2 text-xs text-muted-foreground tabular-nums"
          >
            <span>
              {{ searchItems.length }} Treffer geladen
              <template v-if="searchPages.length > 1"> · Abschnitt {{ searchPages.length }}</template>
            </span>
            <div v-if="searchPages.length > 1" class="flex flex-wrap gap-2">
              <Button
                variant="outline"
                size="sm"
                shape="pill"
                :disabled="searchBusy"
                @click="previousSearchPage"
                >Vorherige Seite</Button
              >
              <Button
                v-if="searchPages.length > 2"
                variant="ghost"
                size="sm"
                shape="pill"
                :disabled="searchBusy"
                @click="resetSearchToFirst"
                >Zum Anfang</Button
              >
            </div>
          </div>
          <div
            v-if="deletableItems.length"
            class="flex flex-wrap items-center gap-2 rounded-xl border border-hairline/80 bg-surface-muted/40 p-3 text-sm"
          >
            <Badge variant="outline" class="tabular-nums">{{ selectedTargets.length }} ausgewählt</Badge>
            <Button
              variant="outline"
              size="sm"
              shape="pill"
              :disabled="searchBusy"
              @click="selectAllDeletable"
            >
              Alle auswählbaren auswählen ({{ deletableItems.length }})
            </Button>
            <Button
              v-if="selectedTargets.length"
              variant="ghost"
              size="sm"
              shape="pill"
              @click="clearSelection"
            >
              Auswahl aufheben
            </Button>
            <Button
              v-if="selectedTargets.length"
              variant="destructive"
              size="sm"
              shape="pill"
              @click="startQueue"
            >
              Auswahl schrittweise löschen ({{ selectedTargets.length }})
            </Button>
          </div>
          <Alert v-if="queue.length" tone="info">
            <div class="flex flex-wrap items-center justify-between gap-2">
              <span class="tabular-nums">
                Warteschlange: Eintrag {{ queueIndex + 1 }} von {{ queue.length }}
              </span>
              <div class="flex flex-wrap gap-2">
                <Button variant="outline" size="sm" shape="pill" @click="skipQueueItem">Überspringen</Button>
                <Button variant="ghost" size="sm" shape="pill" @click="stopQueue">
                  Warteschlange beenden
                </Button>
              </div>
            </div>
          </Alert>
          <p v-if="!searchItems.length" class="text-sm text-muted-foreground">Keine Treffer.</p>
          <ul v-else class="divide-y divide-hairline/80">
            <li
              v-for="item in searchItems"
              :key="item.id"
              class="list-row-virtual flex min-w-0 flex-wrap items-start gap-3 py-2 text-sm wrap-anywhere"
            >
              <Checkbox
                v-if="item.can_delete && isDeletableKind(item.kind)"
                :model-value="selectedSet.has(item.id)"
                :aria-label="item.label + ' für Warteschlange auswählen'"
                @update:model-value="toggleSelection(item.id, $event)"
              />
              <div class="grid min-w-0 flex-1 gap-1">
                <strong>{{ item.label }}</strong>
                <span class="text-muted-foreground tabular-nums">{{ item.owner_label }} {{ item.id }}</span>
                <Button
                  v-if="item.can_delete && isDeletableKind(item.kind)"
                  variant="outline"
                  size="sm"
                  shape="pill"
                  class="justify-self-start text-danger"
                  @click="
                    ((queue = []),
                    (removing = { id: item.id, kind: item.kind as DeletableKind, label: item.label }))
                  "
                  >Endgültig löschen</Button
                >
              </div>
            </li>
          </ul>
          <Alert v-if="searchError" tone="destructive">
            <div class="flex flex-wrap items-center justify-between gap-2">
              <span>Weitere Treffer konnten nicht geladen werden.</span>
              <Button
                v-if="nextCursor"
                size="sm"
                variant="outline"
                shape="pill"
                :disabled="searchBusy"
                @click="search(nextCursor)"
                >Erneut versuchen</Button
              >
            </div>
          </Alert>
          <p v-else-if="searchBusy" class="text-xs text-muted-foreground">
            Weitere Datensätze werden geladen…
          </p>
          <Button
            v-else-if="autoLoadPaused && nextCursor"
            variant="outline"
            size="sm"
            shape="pill"
            class="justify-self-start"
            @click="resumeAutoLoad"
            >Weiter laden</Button
          >
          <InfiniteSentinel v-else-if="nextCursor" :key="nextCursor" @visible="search(nextCursor)" />
        </template>
      </Card>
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
      :can-skip="queue.length > 0"
      @update:open="onDialogOpen"
      @skip="skipQueueItem"
      @deleted="done"
    />
  </section>
</template>
