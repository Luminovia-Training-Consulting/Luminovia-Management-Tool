<script setup lang="ts">
import { computed, defineAsyncComponent, onScopeDispose, ref, shallowRef, watch } from 'vue'
import ExportButton from '~/components/atoms/ExportButton.vue'
import InfiniteSentinel from '~/components/atoms/InfiniteSentinel.vue'
import SearchField from '~/components/atoms/SearchField.vue'
import Alert from '~/components/ui/Alert.vue'
import Badge from '~/components/ui/Badge.vue'
import Button from '~/components/ui/Button.vue'
import Card from '~/components/ui/Card.vue'
import Checkbox from '~/components/ui/Checkbox.vue'
import Select from '~/components/ui/Select.vue'
import { downloadCsv } from '~/lib/csv-export'
import { saveBlob } from '~/lib/document-download'
import { deletionAccess } from '~/lib/entity-removal'
import { archivePage, restoreFile, type ArchivedFile } from '~/lib/files'
import { formatDateTimeDe } from '~/lib/format-cache'
import type { RequestContext } from '~/lib/scoped-rpc'

const PermanentDeletionDialog = defineAsyncComponent(
  () => import('~/components/templates/PermanentDeletionDialog.vue'),
)

const props = defineProps<{ ctx: RequestContext }>()
const emit = defineEmits<{ restored: []; deleted: [] }>()
const controller = new AbortController()
onScopeDispose(() => controller.abort())
function activeCtx(): RequestContext {
  return { ...props.ctx, signal: AbortSignal.any([controller.signal, props.ctx.signal]) }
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
const selectedIds = shallowRef<string[]>([])
const selectedSet = computed(() => new Set(selectedIds.value))
const canDeleteDocs = ref(false)
const deleteQueue = shallowRef<ArchivedFile[]>([])
const deleteTotal = ref(0)
const deleteDone = ref(0)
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

const selectedRows = computed(() => filteredRows.value.filter((item) => selectedSet.value.has(item.id)))
const activeDeleteTarget = computed(() => deleteQueue.value[0])

watch(rows, (next) => {
  const valid = new Set(next.map((item) => item.id))
  selectedIds.value = selectedIds.value.filter((id) => valid.has(id))
})

watch(
  () => props.ctx,
  (nextCtx) => {
    canDeleteDocs.value = false
    const ctx = { ...nextCtx, signal: AbortSignal.any([controller.signal, nextCtx.signal]) }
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
  if (!selecting.value) selectedIds.value = []
}

function toggleRow(id: string, checked: boolean) {
  const next = new Set(selectedIds.value)
  if (checked) next.add(id)
  else next.delete(id)
  selectedIds.value = [...next]
}

function selectAllFiltered() {
  selectedIds.value = filteredRows.value.map((item) => item.id)
}

function clearSelection() {
  selectedIds.value = []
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
      selectedIds.value = selectedIds.value.filter((id) => !restoredIds.has(id))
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
  advancingDelete = false
  deleteQueue.value = targets
}

function requestSinglePermanentDelete(row: ArchivedFile) {
  if (!canDeleteDocs.value || busy.value) return
  error.value = notice.value = ''
  deleteTotal.value = 1
  deleteDone.value = 0
  advancingDelete = false
  deleteQueue.value = [row]
}

function onItemDeleted() {
  const current = deleteQueue.value[0]
  if (!current) return
  advancingDelete = true
  deleteDone.value++
  rows.value = rows.value.filter((item) => item.id !== current.id)
  selectedIds.value = selectedIds.value.filter((id) => id !== current.id)
  emit('deleted')
  const rest = deleteQueue.value.slice(1)
  deleteQueue.value = rest
  if (!rest.length) {
    notice.value = `${deleteDone.value} Datei(en) endgültig gelöscht.`
    deleteTotal.value = 0
    deleteDone.value = 0
  }
}

function onDeleteDialogOpen(open: boolean) {
  if (open) return
  if (advancingDelete) {
    advancingDelete = false
    return
  }
  const finished = deleteDone.value
  deleteQueue.value = []
  deleteTotal.value = 0
  deleteDone.value = 0
  if (finished) notice.value = `${finished} Datei(en) endgültig gelöscht.`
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

void perform()
</script>
<template>
  <Card accent="pink" class="grid min-w-0 gap-3 rounded-2xl p-4 text-sm">
    <div class="flex flex-wrap items-center justify-between gap-2">
      <h3 class="font-display font-semibold">Archivierte persönliche Materialien</h3>
      <div class="flex flex-wrap items-center gap-2">
        <Button
          v-if="rows.length"
          type="button"
          size="sm"
          :variant="selecting ? 'secondary' : 'outline'"
          shape="pill"
          :disabled="busy"
          @click="toggleSelectionMode"
        >
          {{ selecting ? 'Auswahl beenden' : 'Archivauswahl' }}
        </Button>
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
      <Select v-model="sort" aria-label="Archiv-Sortierung">
        <option value="archived_desc">Archiviert: Neueste zuerst</option>
        <option value="archived_asc">Archiviert: Älteste zuerst</option>
        <option value="name_asc">Name: A–Z</option>
        <option value="name_desc">Name: Z–A</option>
      </Select>
    </div>
    <div
      v-if="selecting && filteredRows.length"
      class="flex flex-wrap items-center gap-2 rounded-xl border border-hairline/80 bg-surface-muted/40 p-2.5"
    >
      <Badge variant="outline" class="tabular-nums">{{ selectedRows.length }} ausgewählt</Badge>
      <Button size="sm" variant="outline" shape="pill" :disabled="busy" @click="selectAllFiltered">
        Alle geladenen ({{ filteredRows.length }})
      </Button>
      <Button
        v-if="selectedRows.length"
        size="sm"
        variant="ghost"
        shape="pill"
        :disabled="busy"
        @click="clearSelection"
      >
        Auswahl leeren
      </Button>
      <Button v-if="selectedRows.length" size="sm" shape="pill" :disabled="busy" @click="restoreSelected">
        Auswahl wiederherstellen ({{ selectedRows.length }})
      </Button>
      <Button
        v-if="canDeleteDocs && selectedRows.length"
        size="sm"
        variant="destructive"
        shape="pill"
        :disabled="busy"
        @click="requestPermanentDeleteSelected"
      >
        Endgültig löschen ({{ selectedRows.length }})
      </Button>
    </div>
    <Alert v-if="error" role="alert" tone="destructive">{{ error }}</Alert>
    <Alert v-if="notice" role="status" tone="success">{{ notice }}</Alert>
    <p v-if="!rows.length && !busy && !more">Keine archivierten persönlichen Materialien.</p>
    <p v-else-if="rows.length && !filteredRows.length" class="text-muted-foreground">
      Keine archivierten Dateien entsprechen der Suche.
    </p>
    <article
      v-for="row in filteredRows"
      :key="row.id"
      class="list-row-virtual flex flex-wrap items-center justify-between gap-2 border-t border-hairline/80 pt-2"
    >
      <div class="flex min-w-0 items-center gap-2.5">
        <Checkbox
          v-if="selecting"
          :model-value="selectedSet.has(row.id)"
          :disabled="busy"
          :aria-label="'Archivdatei ' + row.original_name + ' auswählen'"
          @update:model-value="toggleRow(row.id, $event)"
        />
        <span class="wrap-anywhere">{{ row.original_name }} · {{ formatDateTimeDe(row.archived_at) }}</span>
      </div>
      <div v-if="selected === row.id" class="flex flex-wrap gap-2">
        <Button size="sm" shape="pill" :disabled="busy" @click="perform(row)"
          >Wiederherstellung bestätigen</Button
        >
        <Button variant="outline" size="sm" shape="pill" :disabled="busy" @click="selected = ''"
          >Abbrechen</Button
        >
      </div>
      <div v-else class="flex flex-wrap gap-2">
        <Button size="sm" variant="outline" shape="pill" :disabled="busy" @click="selected = row.id"
          >Wiederherstellen</Button
        >
        <Button
          v-if="canDeleteDocs"
          size="sm"
          variant="destructive"
          shape="pill"
          :disabled="busy"
          @click="requestSinglePermanentDelete(row)"
        >
          Endgültig löschen
        </Button>
      </div>
    </article>
    <p v-if="busy" role="status" class="text-muted-foreground">Wird geladen …</p>
    <InfiniteSentinel v-else-if="more && !error" @visible="perform()" />
    <Button v-else-if="more && error" variant="outline" shape="pill" @click="perform()">
      Erneut versuchen
    </Button>
    <PermanentDeletionDialog
      v-if="canDeleteDocs && activeDeleteTarget"
      :key="activeDeleteTarget.id"
      :open="true"
      :ctx="activeCtx()"
      kind="document"
      :target-id="activeDeleteTarget.id"
      :target-label="
        deleteTotal > 1
          ? `${deleteDone + 1} / ${deleteTotal}: ${activeDeleteTarget.original_name}`
          : activeDeleteTarget.original_name
      "
      @update:open="onDeleteDialogOpen"
      @deleted="onItemDeleted"
    />
  </Card>
</template>
