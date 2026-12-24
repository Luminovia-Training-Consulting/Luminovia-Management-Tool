<script setup lang="ts">
import { computed, ref, shallowRef, watch } from 'vue'
import { CheckCircle2, Download, LockKeyhole, Pin } from 'lucide-vue-next'
import { RouterLink, type LocationQueryRaw } from 'vue-router'
import SearchField from '~/components/atoms/SearchField.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import Badge from '~/components/ui/Badge.vue'
import Button from '~/components/ui/Button.vue'
import Card from '~/components/ui/Card.vue'
import Checkbox from '~/components/ui/Checkbox.vue'
import Dialog from '~/components/ui/Dialog.vue'
import Select from '~/components/ui/Select.vue'
import { downloadCsv } from '~/lib/csv-export'
import { saveBlob } from '~/lib/document-download'
import { formatDateTimeDe } from '~/lib/format-cache'
import type { ForumContext, ForumThread, readForum } from '~/lib/forum'

type QuickFilter = 'all' | 'unsolved' | 'solved' | 'pinned' | 'subscribed' | 'locked' | 'mine'
type SortKey = 'activity' | 'newest' | 'posts' | 'title'

const props = defineProps<{
  categories: ForumContext['categories']
  list: Awaited<ReturnType<typeof readForum>>['list']
  actor?: string
  unavailable: boolean
  moderator: boolean
  canDelete?: boolean
  archive: boolean
  busy?: boolean
  directory: LocationQueryRaw
}>()

const search = defineModel<string>('search', { required: true })
const category = defineModel<string>('category', { required: true })

const emit = defineEmits<{
  filter: []
  'toggle-archive': []
  'bulk-moderate': [payload: { ids: string[]; field: 'pinned' | 'locked' | 'archived'; value: boolean }]
  'bulk-delete': [rows: ForumThread[]]
}>()

const quickFilter = ref<QuickFilter>('all')
const sortBy = ref<SortKey>('activity')
const selectedIds = shallowRef<ReadonlySet<string>>(new Set())
const confirmBulkDelete = ref(false)

const filterChips = computed<{ id: QuickFilter; label: string; count: number }[]>(() => {
  const chips: { id: QuickFilter; label: string; count: number }[] = [
    { id: 'all', label: 'Alle', count: props.list.length },
    { id: 'unsolved', label: 'Ungelöst', count: props.list.filter((item) => !item.accepted_post_id).length },
    { id: 'solved', label: 'Gelöst', count: props.list.filter((item) => !!item.accepted_post_id).length },
    { id: 'pinned', label: 'Angeheftet', count: props.list.filter((item) => item.pinned).length },
    { id: 'subscribed', label: 'Abonniert', count: props.list.filter((item) => item.subscribed).length },
    { id: 'locked', label: 'Gesperrt', count: props.list.filter((item) => item.locked).length },
  ]
  if (props.actor) {
    chips.push({
      id: 'mine',
      label: 'Meine Themen',
      count: props.list.filter((item) => item.owner_id === props.actor).length,
    })
  }
  return chips
})

const displayedList = computed(() => {
  const filtered = props.list.filter((item) => {
    if (quickFilter.value === 'unsolved') return !item.accepted_post_id
    if (quickFilter.value === 'solved') return !!item.accepted_post_id
    if (quickFilter.value === 'pinned') return item.pinned
    if (quickFilter.value === 'subscribed') return item.subscribed
    if (quickFilter.value === 'locked') return item.locked
    if (quickFilter.value === 'mine') return !!props.actor && item.owner_id === props.actor
    return true
  })
  const sorted = [...filtered]
  switch (sortBy.value) {
    case 'newest':
      sorted.sort((a, b) => Date.parse(b.created_at) - Date.parse(a.created_at))
      break
    case 'posts':
      sorted.sort(
        (a, b) => b.post_count - a.post_count || Date.parse(b.updated_at) - Date.parse(a.updated_at),
      )
      break
    case 'title':
      sorted.sort((a, b) => a.title.localeCompare(b.title, 'de'))
      break
    default:
      sorted.sort(
        (a, b) => Number(b.pinned) - Number(a.pinned) || Date.parse(b.updated_at) - Date.parse(a.updated_at),
      )
  }
  return sorted
})

const selectedRows = computed(() => displayedList.value.filter((item) => selectedIds.value.has(item.id)))
const hasSelectedActive = computed(() => selectedRows.value.some((item) => !item.archived))
const hasSelectedArchived = computed(() => selectedRows.value.some((item) => item.archived))
const allSelected = computed(
  () => displayedList.value.length > 0 && displayedList.value.every((item) => selectedIds.value.has(item.id)),
)

watch(displayedList, (rows) => {
  if (!selectedIds.value.size) return
  const valid = new Set(rows.map((item) => item.id))
  const next = new Set([...selectedIds.value].filter((id) => valid.has(id)))
  if (next.size !== selectedIds.value.size) selectedIds.value = next
})

function toggleSelect(id: string) {
  const next = new Set(selectedIds.value)
  if (next.has(id)) next.delete(id)
  else next.add(id)
  selectedIds.value = next
}

function selectAll() {
  selectedIds.value = new Set(displayedList.value.map((item) => item.id))
}

function clearSelection() {
  selectedIds.value = new Set()
}

function exportCsv() {
  const rows = selectedRows.value.length ? selectedRows.value : displayedList.value
  if (!rows.length) return
  downloadCsv(
    'forum-themen.csv',
    [
      'Titel',
      'Kategorie',
      'Autor',
      'Beiträge',
      'Status',
      'Angeheftet',
      'Gesperrt',
      'Gelöst',
      'Abonniert',
      'Letzte Aktivität',
    ],
    rows.map((item) => [
      item.title,
      item.category_label_de,
      item.owner_name || 'Mitglied',
      item.post_count,
      item.archived ? 'Archiviert' : 'Aktiv',
      item.pinned ? 'Ja' : 'Nein',
      item.locked ? 'Ja' : 'Nein',
      item.accepted_post_id ? 'Ja' : 'Nein',
      item.subscribed ? 'Ja' : 'Nein',
      formatDateTimeDe(item.updated_at),
    ]),
  )
}

function exportJson() {
  const rows = selectedRows.value.length ? selectedRows.value : displayedList.value
  if (!rows.length) return
  const payload = rows.map((item) => ({
    id: item.id,
    title: item.title,
    category_id: item.category_id,
    category_label_de: item.category_label_de,
    owner_name: item.owner_name || 'Mitglied',
    post_count: item.post_count,
    archived: item.archived,
    pinned: item.pinned,
    locked: item.locked,
    subscribed: item.subscribed,
    accepted_post_id: item.accepted_post_id,
    created_at: item.created_at,
    updated_at: item.updated_at,
  }))
  saveBlob(
    new Blob([JSON.stringify(payload, null, 2)], { type: 'application/json;charset=utf-8' }),
    'forum-themen.json',
  )
}

function bulk(field: 'pinned' | 'locked' | 'archived', value: boolean) {
  const ids =
    field === 'archived'
      ? selectedRows.value.filter((item) => item.archived !== value).map((item) => item.id)
      : [...selectedIds.value]
  if (!ids.length) return
  clearSelection()
  emit('bulk-moderate', { ids, field, value })
}

function confirmDeleteSelection() {
  const rows = [...selectedRows.value]
  confirmBulkDelete.value = false
  if (!rows.length) return
  clearSelection()
  emit('bulk-delete', rows)
}

function onCategoryChange(value: string) {
  category.value = value
  emit('filter')
}
</script>

<template>
  <form class="flex flex-wrap gap-2" @submit.prevent="$emit('filter')">
    <SearchField
      v-model="search"
      class="min-w-40 flex-1"
      label="Themen suchen"
      placeholder="Themen suchen"
      maxlength="200"
    />
    <Select
      :model-value="category"
      class="md:w-48"
      aria-label="Kategorie"
      @update:model-value="onCategoryChange(String($event))"
    >
      <option value="">Alle Kategorien</option>
      <option v-for="c in categories" :key="c.id" :value="c.id">{{ c.label_de }}</option>
    </Select>
    <Select v-model="sortBy" class="md:w-48" aria-label="Sortierung">
      <option value="activity">Letzte Aktivität</option>
      <option value="newest">Neueste zuerst</option>
      <option value="posts">Meiste Beiträge</option>
      <option value="title">Titel (A–Z)</option>
    </Select>
    <Button type="submit" variant="outline" shape="pill">Filtern</Button>
    <Button
      v-if="moderator"
      :variant="archive ? 'tinted' : 'secondary'"
      shape="pill"
      :aria-pressed="archive"
      @click="$emit('toggle-archive')"
      >{{ archive ? 'Archiv ausblenden' : 'Archiv einblenden' }}</Button
    >
  </form>
  <div v-if="list.length" role="group" aria-label="Themen filtern" class="flex flex-wrap items-center gap-2">
    <Button
      v-for="chip in filterChips"
      :key="chip.id"
      type="button"
      size="sm"
      shape="pill"
      :variant="quickFilter === chip.id ? 'tinted' : 'outline'"
      :aria-pressed="quickFilter === chip.id"
      @click="quickFilter = chip.id"
    >
      {{ chip.label }}
      <span class="text-xs opacity-75 tabular-nums">{{ chip.count }}</span>
    </Button>
  </div>
  <div v-if="displayedList.length" class="flex flex-wrap items-center gap-2">
    <Button
      v-if="moderator && !allSelected"
      variant="outline"
      size="sm"
      shape="pill"
      :disabled="busy"
      @click="selectAll"
      >Alle auswählen</Button
    >
    <Button variant="outline" size="sm" shape="pill" :disabled="busy" @click="exportCsv">
      <Download class="size-3.5" aria-hidden="true" />
      {{ selectedIds.size ? `Auswahl als CSV (${selectedIds.size})` : 'CSV exportieren' }}
    </Button>
    <Button variant="outline" size="sm" shape="pill" :disabled="busy" @click="exportJson">
      <Download class="size-3.5" aria-hidden="true" />
      {{ selectedIds.size ? `Auswahl als JSON (${selectedIds.size})` : 'JSON exportieren' }}
    </Button>
    <template v-if="moderator && selectedIds.size">
      <span class="text-sm text-muted-foreground tabular-nums">{{ selectedIds.size }} ausgewählt</span>
      <Button variant="outline" size="sm" shape="pill" :disabled="busy" @click="bulk('pinned', true)"
        >Anheften</Button
      >
      <Button variant="outline" size="sm" shape="pill" :disabled="busy" @click="bulk('pinned', false)"
        >Lösen</Button
      >
      <Button variant="outline" size="sm" shape="pill" :disabled="busy" @click="bulk('locked', true)"
        >Sperren</Button
      >
      <Button variant="outline" size="sm" shape="pill" :disabled="busy" @click="bulk('locked', false)"
        >Entsperren</Button
      >
      <Button
        v-if="hasSelectedActive"
        variant="outline"
        size="sm"
        shape="pill"
        :disabled="busy"
        @click="bulk('archived', true)"
        >Archivieren</Button
      >
      <Button
        v-if="hasSelectedArchived"
        variant="outline"
        size="sm"
        shape="pill"
        :disabled="busy"
        @click="bulk('archived', false)"
        >Wiederherstellen</Button
      >
      <Button
        v-if="canDelete"
        variant="destructive"
        size="sm"
        shape="pill"
        :disabled="busy"
        @click="confirmBulkDelete = true"
        >Endgültig löschen</Button
      >
      <Button variant="ghost" size="sm" shape="pill" :disabled="busy" @click="clearSelection"
        >Auswahl leeren</Button
      >
    </template>
  </div>
  <AsyncState
    v-if="!displayedList.length"
    state="empty"
    :message="
      unavailable
        ? 'Kategorie nicht verfügbar.'
        : list.length
          ? 'Keine Themen für diesen Filter.'
          : 'Keine Themen gefunden.'
    "
  />
  <div v-for="item in displayedList" :key="item.id" class="list-row-virtual flex items-start gap-2">
    <Checkbox
      v-if="moderator"
      :model-value="selectedIds.has(item.id)"
      :disabled="busy"
      :aria-label="'Thema auswählen: ' + item.title"
      class="mt-3 shrink-0"
      @update:model-value="toggleSelect(item.id)"
    />
    <RouterLink
      class="block min-w-0 flex-1 rounded-2xl focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-offset-2"
      :to="{ query: { ...directory, thread: item.id } }"
    >
      <Card :accent="item.archived ? 'slate' : 'blue'" interactive class="space-y-2 rounded-2xl p-4">
        <div class="flex flex-wrap items-center gap-2 text-sm text-muted-foreground">
          <Badge :variant="item.archived ? 'neutral' : 'tone'">{{ item.category_label_de }}</Badge>
          <Badge v-if="item.archived" variant="neutral">Archiviert</Badge>
          <Pin v-if="item.pinned" class="size-4 text-tone" aria-label="Angeheftet" />
          <LockKeyhole v-if="item.locked" class="size-4 text-muted-foreground" aria-label="Gesperrt" />
          <CheckCircle2 v-if="item.accepted_post_id" class="size-4 text-success" aria-label="Gelöst" />
        </div>
        <h3 class="font-display text-base font-semibold wrap-anywhere">{{ item.title }}</h3>
        <p class="text-sm text-muted-foreground tabular-nums">
          {{ item.owner_name || 'Mitglied' }} · {{ item.post_count }} Beiträge · Letzte Aktivität
          {{ formatDateTimeDe(item.updated_at) }}
        </p>
      </Card>
    </RouterLink>
  </div>
  <Dialog
    :open="confirmBulkDelete"
    title="Ausgewählte Themen endgültig löschen?"
    :description="`${selectedRows.length} Thema/Themen werden schrittweise zur endgültigen Löschung geöffnet.`"
    @update:open="(value: boolean) => !value && (confirmBulkDelete = false)"
  >
    <template #footer>
      <div class="flex flex-wrap justify-end gap-2">
        <Button variant="outline" :disabled="busy" @click="confirmBulkDelete = false">Abbrechen</Button>
        <Button variant="destructive" :disabled="busy || !selectedRows.length" @click="confirmDeleteSelection"
          >Fortfahren</Button
        >
      </div>
    </template>
  </Dialog>
</template>
