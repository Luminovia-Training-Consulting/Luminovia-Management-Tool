<script setup lang="ts">
import { computed, shallowRef, watch } from 'vue'
import { CheckCircle2, LockKeyhole, Pin } from 'lucide-vue-next'
import { RouterLink, type LocationQueryRaw } from 'vue-router'
import SearchField from '~/components/atoms/SearchField.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import Badge from '~/components/ui/Badge.vue'
import Button from '~/components/ui/Button.vue'
import Card from '~/components/ui/Card.vue'
import Checkbox from '~/components/ui/Checkbox.vue'
import Select from '~/components/ui/Select.vue'
import { formatDateTimeDe } from '~/lib/format-cache'
import type { ForumContext, readForum } from '~/lib/forum'

const props = defineProps<{
  categories: ForumContext['categories']
  list: Awaited<ReturnType<typeof readForum>>['list']
  unavailable: boolean
  moderator: boolean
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
}>()

const selectedIds = shallowRef<ReadonlySet<string>>(new Set())
const selectedRows = computed(() => props.list.filter((item) => selectedIds.value.has(item.id)))
const hasSelectedActive = computed(() => selectedRows.value.some((item) => !item.archived))
const hasSelectedArchived = computed(() => selectedRows.value.some((item) => item.archived))
const allSelected = computed(
  () => props.list.length > 0 && props.list.every((item) => selectedIds.value.has(item.id)),
)

watch(
  () => props.list,
  (rows) => {
    const valid = new Set(rows.map((item) => item.id))
    const next = new Set([...selectedIds.value].filter((id) => valid.has(id)))
    if (next.size !== selectedIds.value.size) selectedIds.value = next
  },
)

function toggleSelect(id: string) {
  const next = new Set(selectedIds.value)
  if (next.has(id)) next.delete(id)
  else next.add(id)
  selectedIds.value = next
}

function selectAll() {
  selectedIds.value = new Set(props.list.map((item) => item.id))
}

function clearSelection() {
  selectedIds.value = new Set()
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
  <div v-if="moderator && list.length" class="flex flex-wrap items-center gap-2">
    <Button v-if="!allSelected" variant="outline" size="sm" shape="pill" :disabled="busy" @click="selectAll"
      >Alle auswählen</Button
    >
    <template v-if="selectedIds.size">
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
      <Button variant="ghost" size="sm" shape="pill" :disabled="busy" @click="clearSelection"
        >Auswahl leeren</Button
      >
    </template>
  </div>
  <AsyncState
    v-if="!list.length"
    state="empty"
    :message="unavailable ? 'Kategorie nicht verfügbar.' : 'Keine Themen gefunden.'"
  />
  <div v-for="item in list" :key="item.id" class="list-row-virtual flex items-start gap-2">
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
</template>
