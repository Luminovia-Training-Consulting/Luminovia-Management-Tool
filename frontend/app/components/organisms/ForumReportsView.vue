<script setup lang="ts">
import { computed, ref, shallowRef, watch } from 'vue'
import { RouterLink, type LocationQueryRaw } from 'vue-router'
import AsyncState from '~/components/molecules/AsyncState.vue'
import Badge from '~/components/ui/Badge.vue'
import Button from '~/components/ui/Button.vue'
import Card from '~/components/ui/Card.vue'
import Checkbox from '~/components/ui/Checkbox.vue'
import { formatDateTimeDe } from '~/lib/format-cache'
import type { ForumAction, ForumContext } from '~/lib/forum'

type ReportFilter = 'all' | 'open' | 'resolved'

const props = defineProps<{
  reports: ForumContext['reports']
  directory: LocationQueryRaw
  busy: boolean
}>()

const emit = defineEmits<{
  action: [input: ForumAction]
  'resolve-bulk': [ids: string[]]
}>()

const statusFilter = ref<ReportFilter>('all')
const selectedIds = shallowRef<ReadonlySet<string>>(new Set())

const openCount = computed(() => props.reports.filter((row) => row.status !== 'resolved').length)
const resolvedCount = computed(() => props.reports.filter((row) => row.status === 'resolved').length)
const filterChips = computed<{ id: ReportFilter; label: string; count: number }[]>(() => [
  { id: 'all', label: 'Alle', count: props.reports.length },
  { id: 'open', label: 'Offen', count: openCount.value },
  { id: 'resolved', label: 'Erledigt', count: resolvedCount.value },
])
const visibleReports = computed(() =>
  props.reports.filter((row) => {
    if (statusFilter.value === 'open') return row.status !== 'resolved'
    if (statusFilter.value === 'resolved') return row.status === 'resolved'
    return true
  }),
)
const openVisible = computed(() => visibleReports.value.filter((row) => row.status !== 'resolved'))
const selectedOpenIds = computed(() =>
  openVisible.value.filter((row) => selectedIds.value.has(row.id)).map((row) => row.id),
)
const allOpenSelected = computed(
  () => openVisible.value.length > 0 && openVisible.value.every((row) => selectedIds.value.has(row.id)),
)

watch(visibleReports, (rows) => {
  if (!selectedIds.value.size) return
  const valid = new Set(rows.map((row) => row.id))
  const next = new Set([...selectedIds.value].filter((id) => valid.has(id)))
  if (next.size !== selectedIds.value.size) selectedIds.value = next
})

function toggleSelect(id: string) {
  const next = new Set(selectedIds.value)
  if (next.has(id)) next.delete(id)
  else next.add(id)
  selectedIds.value = next
}

function selectAllOpen() {
  selectedIds.value = new Set(openVisible.value.map((row) => row.id))
}

function clearSelection() {
  selectedIds.value = new Set()
}

function resolveSelected() {
  const ids = [...selectedOpenIds.value]
  if (!ids.length) return
  clearSelection()
  emit('resolve-bulk', ids)
}
</script>

<template>
  <h3 class="font-display text-xl font-semibold">Meldungen</h3>
  <div v-if="reports.length" role="group" aria-label="Meldungen filtern" class="flex flex-wrap gap-2">
    <Button
      v-for="chip in filterChips"
      :key="chip.id"
      type="button"
      size="sm"
      shape="pill"
      :variant="statusFilter === chip.id ? 'tinted' : 'outline'"
      :aria-pressed="statusFilter === chip.id"
      @click="statusFilter = chip.id"
    >
      {{ chip.label }}
      <span class="text-xs opacity-75 tabular-nums">{{ chip.count }}</span>
    </Button>
  </div>
  <div v-if="openVisible.length" class="flex flex-wrap items-center gap-2">
    <Button
      v-if="!allOpenSelected"
      type="button"
      variant="outline"
      size="sm"
      shape="pill"
      :disabled="busy"
      @click="selectAllOpen"
      >Alle offenen auswählen</Button
    >
    <template v-if="selectedOpenIds.length">
      <span class="text-sm text-muted-foreground tabular-nums">{{ selectedOpenIds.length }} ausgewählt</span>
      <Button type="button" size="sm" shape="pill" :disabled="busy" @click="resolveSelected"
        >Auswahl als erledigt markieren ({{ selectedOpenIds.length }})</Button
      >
      <Button type="button" variant="ghost" size="sm" shape="pill" :disabled="busy" @click="clearSelection"
        >Auswahl leeren</Button
      >
    </template>
  </div>
  <AsyncState
    v-if="!visibleReports.length"
    state="empty"
    :message="reports.length ? 'Keine Meldungen für diesen Filter.' : undefined"
  />
  <Card v-for="r in visibleReports" :key="r.id" accent="peach" class="space-y-3 rounded-2xl">
    <div class="flex flex-wrap items-center gap-2">
      <Checkbox
        v-if="r.status !== 'resolved'"
        :model-value="selectedIds.has(r.id)"
        :disabled="busy"
        :aria-label="'Meldung auswählen: ' + r.reason"
        class="min-h-8 shrink-0"
        @update:model-value="toggleSelect(r.id)"
      />
      <Badge :variant="r.status === 'resolved' ? 'success' : 'warning'">
        {{ r.status === 'resolved' ? 'Erledigt' : 'Offen' }}
      </Badge>
      <p class="text-sm text-muted-foreground tabular-nums">
        {{ r.reporter_name || 'Mitglied' }} · {{ formatDateTimeDe(r.created_at) }}
      </p>
    </div>
    <p class="text-sm wrap-anywhere">{{ r.reason }}</p>
    <div class="flex flex-wrap gap-2">
      <Button as-child variant="outline" size="sm" shape="pill">
        <RouterLink :to="{ query: { ...directory, thread: r.thread_id }, hash: '#post-' + r.post_id }"
          >Zum Beitrag</RouterLink
        >
      </Button>
      <Button
        size="sm"
        shape="pill"
        :disabled="busy"
        @click="$emit('action', { action: 'resolve', id: r.id })"
        >{{ r.status === 'resolved' ? 'Wieder öffnen' : 'Als erledigt markieren' }}</Button
      >
    </div>
  </Card>
</template>
