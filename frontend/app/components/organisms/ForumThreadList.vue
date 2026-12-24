<script setup lang="ts">
import { computed, ref, shallowRef, watch } from 'vue'
import { RouterLink, type LocationQueryRaw } from 'vue-router'
import SearchField from '~/components/atoms/SearchField.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import { downloadCsv } from '~/lib/csv-export'
import { saveBlob } from '~/lib/document-download'
import { formatDateTimeDe } from '~/lib/format-cache'
import type { ForumContext, ForumThread, readForum } from '~/lib/forum'
import { fromSelectValue, selectItem, toSelectValue } from '~/lib/select-items'
import { portalCardClass } from '~/lib/tones'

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

const sortItems: { label: string; value: SortKey }[] = [
  { value: 'activity', label: 'Letzte Aktivität' },
  { value: 'newest', label: 'Neueste zuerst' },
  { value: 'posts', label: 'Meiste Beiträge' },
  { value: 'title', label: 'Titel (A–Z)' },
]
const categoryItems = computed(() => [
  selectItem('Alle Kategorien', ''),
  ...props.categories.map((c) => selectItem(c.label_de, c.id)),
])

function onSortChange(value: unknown) {
  const next = sortItems.find((item) => item.value === String(value ?? ''))
  if (next) sortBy.value = next.value
}

function setSelected(id: string, checked: boolean) {
  const next = new Set(selectedIds.value)
  if (checked) next.add(id)
  else next.delete(id)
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
    <USelect
      :model-value="toSelectValue(category)"
      :items="categoryItems"
      value-key="value"
      label-key="label"
      class="md:w-48"
      aria-label="Kategorie"
      @update:model-value="onCategoryChange(fromSelectValue($event))"
    />
    <USelect
      :model-value="sortBy"
      :items="sortItems"
      value-key="value"
      label-key="label"
      class="md:w-48"
      aria-label="Sortierung"
      @update:model-value="onSortChange"
    />
    <UButton type="submit" color="neutral" variant="outline" class="rounded-full">Filtern</UButton>
    <UButton
      v-if="moderator"
      :color="archive ? 'primary' : 'neutral'"
      variant="soft"
      :class="['rounded-full', archive && 'ring-1 ring-inset ring-primary/25']"
      :aria-pressed="archive"
      @click="$emit('toggle-archive')"
      >{{ archive ? 'Archiv ausblenden' : 'Archiv einblenden' }}</UButton
    >
  </form>
  <div v-if="list.length" role="group" aria-label="Themen filtern" class="flex flex-wrap items-center gap-2">
    <UButton
      v-for="chip in filterChips"
      :key="chip.id"
      type="button"
      size="sm"
      :color="quickFilter === chip.id ? 'primary' : 'neutral'"
      :variant="quickFilter === chip.id ? 'soft' : 'outline'"
      :class="['rounded-full', quickFilter === chip.id && 'ring-1 ring-inset ring-primary/25']"
      :aria-pressed="quickFilter === chip.id"
      @click="quickFilter = chip.id"
    >
      {{ chip.label }}
      <span class="text-xs opacity-75 tabular-nums">{{ chip.count }}</span>
    </UButton>
  </div>
  <div v-if="displayedList.length" class="flex flex-wrap items-center gap-2">
    <UButton
      v-if="moderator && !allSelected"
      color="neutral"
      variant="outline"
      size="sm"
      class="rounded-full"
      :disabled="busy"
      @click="selectAll"
      >Alle auswählen</UButton
    >
    <UButton
      color="neutral"
      variant="outline"
      size="sm"
      icon="i-lucide-download"
      class="rounded-full"
      :disabled="busy"
      @click="exportCsv"
    >
      {{ selectedIds.size ? `Auswahl als CSV (${selectedIds.size})` : 'CSV exportieren' }}
    </UButton>
    <UButton
      color="neutral"
      variant="outline"
      size="sm"
      icon="i-lucide-download"
      class="rounded-full"
      :disabled="busy"
      @click="exportJson"
    >
      {{ selectedIds.size ? `Auswahl als JSON (${selectedIds.size})` : 'JSON exportieren' }}
    </UButton>
    <template v-if="moderator && selectedIds.size">
      <span class="text-sm text-muted-foreground tabular-nums">{{ selectedIds.size }} ausgewählt</span>
      <UButton
        color="neutral"
        variant="outline"
        size="sm"
        class="rounded-full"
        :disabled="busy"
        @click="bulk('pinned', true)"
        >Anheften</UButton
      >
      <UButton
        color="neutral"
        variant="outline"
        size="sm"
        class="rounded-full"
        :disabled="busy"
        @click="bulk('pinned', false)"
        >Lösen</UButton
      >
      <UButton
        color="neutral"
        variant="outline"
        size="sm"
        class="rounded-full"
        :disabled="busy"
        @click="bulk('locked', true)"
        >Sperren</UButton
      >
      <UButton
        color="neutral"
        variant="outline"
        size="sm"
        class="rounded-full"
        :disabled="busy"
        @click="bulk('locked', false)"
        >Entsperren</UButton
      >
      <UButton
        v-if="hasSelectedActive"
        color="neutral"
        variant="outline"
        size="sm"
        class="rounded-full"
        :disabled="busy"
        @click="bulk('archived', true)"
        >Archivieren</UButton
      >
      <UButton
        v-if="hasSelectedArchived"
        color="neutral"
        variant="outline"
        size="sm"
        class="rounded-full"
        :disabled="busy"
        @click="bulk('archived', false)"
        >Wiederherstellen</UButton
      >
      <UButton
        v-if="canDelete"
        color="error"
        variant="solid"
        size="sm"
        class="rounded-full"
        :disabled="busy"
        @click="confirmBulkDelete = true"
        >Endgültig löschen</UButton
      >
      <UButton
        color="neutral"
        variant="ghost"
        size="sm"
        class="rounded-full"
        :disabled="busy"
        @click="clearSelection"
        >Auswahl leeren</UButton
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
    <UCheckbox
      v-if="moderator"
      :model-value="selectedIds.has(item.id)"
      :disabled="busy"
      :aria-label="'Thema auswählen: ' + item.title"
      class="mt-3 shrink-0"
      @update:model-value="setSelected(item.id, $event === true)"
    />
    <RouterLink
      class="block min-w-0 flex-1 rounded-2xl focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-offset-2"
      :to="{ query: { ...directory, thread: item.id } }"
    >
      <UCard
        :class="[
          portalCardClass({ accent: item.archived ? 'slate' : 'blue', interactive: true }),
          'rounded-2xl',
        ]"
        :ui="{ body: 'space-y-2 p-4' }"
      >
        <div class="flex flex-wrap items-center gap-2 text-sm text-muted-foreground">
          <UBadge
            color="neutral"
            :variant="item.archived ? 'outline' : 'soft'"
            :class="!item.archived && 'bg-tone/15 text-tone ring-1 ring-inset ring-tone/30'"
            >{{ item.category_label_de }}</UBadge
          >
          <UBadge v-if="item.archived" color="neutral" variant="outline">Archiviert</UBadge>
          <UIcon v-if="item.pinned" name="i-lucide-pin" class="size-4 text-tone" aria-label="Angeheftet" />
          <UIcon
            v-if="item.locked"
            name="i-lucide-lock-keyhole"
            class="size-4 text-muted-foreground"
            aria-label="Gesperrt"
          />
          <UIcon
            v-if="item.accepted_post_id"
            name="i-lucide-circle-check"
            class="size-4 text-success"
            aria-label="Gelöst"
          />
        </div>
        <h3 class="font-display text-base font-semibold wrap-anywhere">{{ item.title }}</h3>
        <p class="text-sm text-muted-foreground tabular-nums">
          {{ item.owner_name || 'Mitglied' }} · {{ item.post_count }} Beiträge · Letzte Aktivität
          {{ formatDateTimeDe(item.updated_at) }}
        </p>
      </UCard>
    </RouterLink>
  </div>
  <UModal
    :open="confirmBulkDelete"
    title="Ausgewählte Themen endgültig löschen?"
    :description="`${selectedRows.length} Thema/Themen werden schrittweise zur endgültigen Löschung geöffnet.`"
    :dismissible="!busy"
    @update:open="
      (value) => {
        if (!value) confirmBulkDelete = false
      }
    "
  >
    <template #footer>
      <div class="flex flex-wrap justify-end gap-2">
        <UButton color="neutral" variant="outline" :disabled="busy" @click="confirmBulkDelete = false"
          >Abbrechen</UButton
        >
        <UButton
          color="error"
          variant="solid"
          :disabled="busy || !selectedRows.length"
          @click="confirmDeleteSelection"
          >Fortfahren</UButton
        >
      </div>
    </template>
  </UModal>
</template>
