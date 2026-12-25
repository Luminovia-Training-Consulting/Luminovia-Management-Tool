<script setup lang="ts">
import { computed, defineAsyncComponent, onScopeDispose, ref, shallowRef, watch } from 'vue'
import ExportButton from '~/components/atoms/ExportButton.vue'
import InfiniteSentinel from '~/components/atoms/InfiniteSentinel.vue'
import SearchField from '~/components/atoms/SearchField.vue'
import { useSelection } from '~/composables/useSelection'
import { downloadCsv } from '~/lib/csv-export'
import { saveBlob } from '~/lib/document-download'
import { deletionAccess } from '~/lib/entity-removal'
import { abortSignalAny } from '~/lib/abort-signal'
import { archivePage, restoreFile, type ArchivedFile } from '~/lib/files'
import { formatDateTimeDe } from '~/lib/format-cache'
import { invalidateDomainQueries } from '~/lib/query-client'
import type { RequestContext } from '~/lib/scoped-rpc'
import { selectItem, type PortalSelectItem } from '~/lib/select-items'
import { portalCardClass } from '~/lib/tones'

const PermanentDeletionDialog = defineAsyncComponent(
  () => import('~/components/templates/PermanentDeletionDialog.vue'),
)

const props = defineProps<{ ctx: RequestContext }>()
const emit = defineEmits<{ restored: []; deleted: [] }>()
const controller = new AbortController()
onScopeDispose(() => controller.abort())
function activeCtx(): RequestContext {
  return { ...props.ctx, signal: abortSignalAny([controller.signal, props.ctx.signal]) }
}

type ArchiveSort = 'archived_desc' | 'archived_asc' | 'name_asc' | 'name_desc'
const rows = shallowRef<ArchivedFile[]>([])
const last = shallowRef<ArchivedFile>()
const more = ref(true)
const busy = ref(false)
const error = ref('')
const selected = ref('')
const notice = ref('')
const search = ref('')
const sort = ref<ArchiveSort>('archived_desc')
const selecting = ref(false)
const selection = useSelection()
const shiftPressed = ref(false)
const canDeleteDocs = ref(false)
const deleteQueue = shallowRef<ArchivedFile[]>([])
const deleteTotal = ref(0)
const deleteDone = ref(0)
const deleteSkipped = ref(0)
let advancingDelete = false

const filteredRows = computed(() => {
  const term = search.value.trim().toLocaleLowerCase('de')
  const matched = term
    ? rows.value.filter((item) => item.original_name.toLocaleLowerCase('de').includes(term))
    : [...rows.value]
  switch (sort.value) {
    case 'archived_asc':
      return matched.sort((a, b) => a.archived_at.localeCompare(b.archived_at))
    case 'name_asc':
      return matched.sort((a, b) =>
        a.original_name.localeCompare(b.original_name, 'de', { sensitivity: 'base' }),
      )
    case 'name_desc':
      return matched.sort((a, b) =>
        b.original_name.localeCompare(a.original_name, 'de', { sensitivity: 'base' }),
      )
    default:
      return matched.sort((a, b) => b.archived_at.localeCompare(a.archived_at))
  }
})
const filteredIds = computed(() => filteredRows.value.map((item) => item.id))

const selectedRows = computed(() => filteredRows.value.filter((item) => selection.has(item.id)))
const activeDeleteTarget = computed(() => deleteQueue.value[0])

watch(rows, (next) => {
  const valid = new Set(next.map((item) => item.id))
  const pruned = selection.selected.value.filter((id) => valid.has(id))
  if (pruned.length !== selection.count.value) selection.setAll(pruned)
})

watch(
  () => props.ctx,
  (nextCtx) => {
    canDeleteDocs.value = false
    const ctx = { ...nextCtx, signal: abortSignalAny([controller.signal, nextCtx.signal]) }
    void deletionAccess(ctx)
      .then((access) => {
        if (!ctx.signal.aborted && props.ctx === nextCtx) {
          canDeleteDocs.value = access.kinds.includes('document')
        }
      })
      .catch(() => {})
  },
  { immediate: true },
)

function toggleSelectionMode() {
  selecting.value = !selecting.value
  if (!selecting.value) selection.clear()
}

function toggleRow(id: string, checked: boolean) {
  const withShift = shiftPressed.value
  shiftPressed.value = false
  selection.toggle(id, { checked, shiftKey: withShift, orderedIds: filteredIds.value })
}

function selectAllFiltered() {
  selection.setAll(filteredIds.value)
}

function clearSelection() {
  selection.clear()
}

async function perform(item?: ArchivedFile) {
  const ctx = activeCtx()
  if (busy.value || ctx.signal.aborted) return
  busy.value = true
  error.value = notice.value = ''
  try {
    if (item) {
      if (item.id !== selected.value || !rows.value.includes(item)) return
      await restoreFile(ctx, item)
      if (ctx.signal.aborted) return
      rows.value = rows.value.filter((file) => file.id !== item.id)
      selected.value = ''
      invalidateDomainQueries('files:', 'files:discovery')
      notice.value = 'Material wiederhergestellt.'
      emit('restored')
    } else {
      const page = await archivePage(ctx, last.value)
      if (ctx.signal.aborted) return
      rows.value = [...rows.value, ...page]
      last.value = page.at(-1)
      more.value = page.length === 30
    }
  } catch {
    if (!ctx.signal.aborted)
      error.value = item
        ? 'Wiederherstellung nicht bestätigt. Bitte öffne das Archiv erneut.'
        : 'Archiv konnte nicht geladen werden.'
  } finally {
    busy.value = false
  }
}

async function restoreSelected() {
  const targets = [...selectedRows.value]
  const ctx = activeCtx()
  if (!targets.length || busy.value || ctx.signal.aborted) return
  busy.value = true
  error.value = notice.value = ''
  let ok = 0
  const restoredIds = new Set<string>()
  const failed: string[] = []
  try {
    for (const item of targets) {
      if (ctx.signal.aborted) break
      try {
        await restoreFile(ctx, item)
        restoredIds.add(item.id)
        ok++
      } catch {
        failed.push(item.original_name)
      }
    }
    if (ctx.signal.aborted) return
    if (restoredIds.size) {
      rows.value = rows.value.filter((item) => !restoredIds.has(item.id))
      selection.setAll(selection.selected.value.filter((id) => !restoredIds.has(id)))
      invalidateDomainQueries('files:', 'files:discovery')
      emit('restored')
    }
    if (ok) notice.value = `${ok} Material(ien) wiederhergestellt.`
    if (failed.length) error.value = `Nicht wiederhergestellt: ${failed.join(', ')}.`
  } finally {
    busy.value = false
  }
}

function requestPermanentDeleteSelected() {
  const targets = [...selectedRows.value]
  if (!canDeleteDocs.value || !targets.length || busy.value) return
  error.value = notice.value = ''
  deleteTotal.value = targets.length
  deleteDone.value = 0
  deleteSkipped.value = 0
  advancingDelete = false
  deleteQueue.value = targets
}

function requestSinglePermanentDelete(row: ArchivedFile) {
  if (!canDeleteDocs.value || busy.value) return
  error.value = notice.value = ''
  deleteTotal.value = 1
  deleteDone.value = 0
  deleteSkipped.value = 0
  advancingDelete = false
  deleteQueue.value = [row]
}

function formatDeleteSummary(finished: number, skipped: number) {
  if (!finished && !skipped) return ''
  const parts = [`${finished} Datei(en) endgültig gelöscht`]
  if (skipped) parts.push(`${skipped} übersprungen`)
  return `${parts.join(', ')}.`
}

function finishDeleteQueue() {
  const summary = formatDeleteSummary(deleteDone.value, deleteSkipped.value)
  deleteQueue.value = []
  deleteTotal.value = 0
  deleteDone.value = 0
  deleteSkipped.value = 0
  advancingDelete = false
  if (summary) notice.value = summary
}

function onItemDeleted() {
  const current = deleteQueue.value[0]
  if (!current) return
  advancingDelete = true
  deleteDone.value++
  rows.value = rows.value.filter((item) => item.id !== current.id)
  selection.toggle(current.id, false)
  invalidateDomainQueries('files:', 'files:discovery', 'deletion:access')
  emit('deleted')
  const rest = deleteQueue.value.slice(1)
  deleteQueue.value = rest
  if (!rest.length) finishDeleteQueue()
}

function skipDeleteItem() {
  if (deleteQueue.value.length <= 1) return
  advancingDelete = false
  deleteSkipped.value++
  const rest = deleteQueue.value.slice(1)
  if (!rest.length) {
    finishDeleteQueue()
  } else {
    deleteQueue.value = rest
  }
}

function onDeleteDialogOpen(open: boolean) {
  if (open) return
  if (advancingDelete) {
    advancingDelete = false
    return
  }
  finishDeleteQueue()
}

function exportArchiveCsv() {
  const targets = selectedRows.value.length ? selectedRows.value : filteredRows.value
  if (!targets.length) return
  downloadCsv(
    'luminovia-dateiarchiv.csv',
    ['ID', 'Dateiname', 'Archiviert am'],
    targets.map((item) => [item.id, item.original_name, item.archived_at]),
  )
}

function exportArchiveJson() {
  const targets = selectedRows.value.length ? selectedRows.value : filteredRows.value
  if (!targets.length) return
  saveBlob(
    new Blob([JSON.stringify(targets, null, 2)], { type: 'application/json;charset=utf-8' }),
    'luminovia-dateiarchiv.json',
  )
}

const sortItems: PortalSelectItem[] = [
  selectItem('Archiviert: Neueste zuerst', 'archived_desc'),
  selectItem('Archiviert: Älteste zuerst', 'archived_asc'),
  selectItem('Name: A–Z', 'name_asc'),
  selectItem('Name: Z–A', 'name_desc'),
]
function setSort(value: unknown) {
  if (
    value === 'archived_desc' ||
    value === 'archived_asc' ||
    value === 'name_asc' ||
    value === 'name_desc'
  ) {
    sort.value = value
  }
}

void perform()
</script>
<template>
  <UCard
    :class="[portalCardClass({ accent: 'pink' }), 'min-w-0 rounded-2xl text-sm']"
    :ui="{ body: 'grid min-w-0 gap-3 p-4' }"
  >
    <div class="flex flex-wrap items-center justify-between gap-2">
      <h3 class="font-display font-semibold">Archivierte persönliche Materialien</h3>
      <div class="flex flex-wrap items-center gap-2">
        <UButton
          v-if="rows.length"
          type="button"
          size="sm"
          color="neutral"
          :variant="selecting ? 'soft' : 'outline'"
          class="rounded-full"
          :disabled="busy"
          @click="toggleSelectionMode"
        >
          {{ selecting ? 'Auswahl beenden' : 'Archivauswahl' }}
        </UButton>
        <ExportButton format="csv" :disabled="!filteredRows.length || busy" @click="exportArchiveCsv">
          {{ selectedRows.length ? `CSV (${selectedRows.length})` : 'CSV' }}
        </ExportButton>
        <ExportButton format="json" :disabled="!filteredRows.length || busy" @click="exportArchiveJson">
          {{ selectedRows.length ? `JSON (${selectedRows.length})` : 'JSON' }}
        </ExportButton>
      </div>
    </div>
    <div v-if="rows.length" class="grid gap-2 sm:grid-cols-[1fr_14rem]">
      <SearchField
        v-model="search"
        label="Archiv durchsuchen"
        placeholder="Dateiname suchen"
        maxlength="120"
      />
      <USelect
        :model-value="sort"
        :items="sortItems"
        value-key="value"
        label-key="label"
        aria-label="Archiv-Sortierung"
        class="w-full"
        @update:model-value="setSort"
      />
    </div>
    <div
      v-if="selecting && filteredRows.length"
      class="flex flex-wrap items-center gap-2 rounded-xl border border-hairline/80 bg-surface-muted/40 p-2.5"
    >
      <UBadge color="neutral" variant="outline" class="tabular-nums"
        >{{ selectedRows.length }} ausgewählt</UBadge
      >
      <UButton
        size="sm"
        color="neutral"
        variant="outline"
        class="rounded-full"
        :disabled="busy"
        @click="selectAllFiltered"
      >
        Alle geladenen ({{ filteredRows.length }})
      </UButton>
      <UButton
        v-if="selectedRows.length"
        size="sm"
        color="neutral"
        variant="ghost"
        class="rounded-full"
        :disabled="busy"
        @click="clearSelection"
      >
        Auswahl leeren
      </UButton>
      <UButton
        v-if="selectedRows.length"
        size="sm"
        color="primary"
        variant="solid"
        class="rounded-full"
        :disabled="busy"
        @click="restoreSelected"
      >
        Auswahl wiederherstellen ({{ selectedRows.length }})
      </UButton>
      <UButton
        v-if="canDeleteDocs && selectedRows.length"
        size="sm"
        color="error"
        variant="solid"
        class="rounded-full"
        :disabled="busy"
        @click="requestPermanentDeleteSelected"
      >
        Endgültig löschen ({{ selectedRows.length }})
      </UButton>
    </div>
    <UAlert v-if="error" role="alert" color="error" variant="soft" :description="error" />
    <UAlert v-if="notice" role="status" color="success" variant="soft" :description="notice" />
    <p v-if="!rows.length && !busy && !more">Keine archivierten persönlichen Materialien.</p>
    <p v-else-if="rows.length && !filteredRows.length" class="text-muted">
      Keine archivierten Dateien entsprechen der Suche.
    </p>
    <article
      v-for="row in filteredRows"
      :key="row.id"
      class="list-row-virtual flex flex-wrap items-center justify-between gap-2 border-t border-hairline/80 pt-2"
    >
      <div class="flex min-w-0 items-center gap-2.5">
        <div v-if="selecting" class="shrink-0" @pointerdown.capture="shiftPressed = $event.shiftKey">
          <UCheckbox
            :model-value="selection.has(row.id)"
            :disabled="busy"
            :aria-label="'Archivdatei ' + row.original_name + ' auswählen'"
            @update:model-value="toggleRow(row.id, $event === true)"
          />
        </div>
        <span class="wrap-anywhere">{{ row.original_name }} · {{ formatDateTimeDe(row.archived_at) }}</span>
      </div>
      <div v-if="selected === row.id" class="flex flex-wrap gap-2">
        <UButton
          size="sm"
          color="primary"
          variant="solid"
          class="rounded-full"
          :disabled="busy"
          @click="perform(row)"
          >Wiederherstellung bestätigen</UButton
        >
        <UButton
          color="neutral"
          variant="outline"
          size="sm"
          class="rounded-full"
          :disabled="busy"
          @click="selected = ''"
          >Abbrechen</UButton
        >
      </div>
      <div v-else class="flex flex-wrap gap-2">
        <UButton
          size="sm"
          color="neutral"
          variant="outline"
          class="rounded-full"
          :disabled="busy"
          @click="selected = row.id"
          >Wiederherstellen</UButton
        >
        <UButton
          v-if="canDeleteDocs"
          size="sm"
          color="error"
          variant="solid"
          class="rounded-full"
          :disabled="busy"
          @click="requestSinglePermanentDelete(row)"
        >
          Endgültig löschen
        </UButton>
      </div>
    </article>
    <p v-if="busy" role="status" class="text-muted">Wird geladen …</p>
    <InfiniteSentinel v-else-if="more && !error" @visible="perform()" />
    <UButton
      v-else-if="more && error"
      color="neutral"
      variant="outline"
      class="rounded-full"
      @click="perform()"
    >
      Erneut versuchen
    </UButton>
    <PermanentDeletionDialog
      v-if="canDeleteDocs && activeDeleteTarget"
      :key="activeDeleteTarget.id"
      :open="true"
      :ctx="activeCtx()"
      kind="document"
      :target-id="activeDeleteTarget.id"
      :target-label="
        deleteTotal > 1
          ? `${deleteDone + deleteSkipped + 1} / ${deleteTotal}: ${activeDeleteTarget.original_name}`
          : activeDeleteTarget.original_name
      "
      :can-skip="deleteQueue.length > 1"
      @update:open="onDeleteDialogOpen"
      @skip="skipDeleteItem"
      @deleted="onItemDeleted"
    />
  </UCard>
</template>
