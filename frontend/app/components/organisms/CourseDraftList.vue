<script lang="ts">
const pendingBulkQueue: { ids: string[]; lastId: string; expiresAt: number } = {
  ids: [],
  lastId: '',
  expiresAt: 0,
}
</script>
<script setup lang="ts">
import { computed, onMounted, ref, shallowRef } from 'vue'
import type { Draft } from '~/lib/course-creator'
import { selectItem } from '~/lib/select-items'
import SearchField from '~/components/atoms/SearchField.vue'

const props = defineProps<{
  entries: Draft[]
  busy: boolean
}>()

const discard = defineModel<string>('discard', { required: true })

const emit = defineEmits<{
  start: []
  openCourse: [runId: string]
  continue: [draftId: string]
  duplicate: [row: Draft]
  discardConfirm: [row: Draft]
}>()

const search = ref('')
const statusFilter = ref<'all' | 'editing' | 'converted'>('all')
const statusFilterItems = computed(() => [
  selectItem(`Alle (${props.entries.length})`, 'all'),
  selectItem('In Bearbeitung', 'editing'),
  selectItem('Umgewandelt', 'converted'),
])
function updateStatusFilter(value: unknown) {
  if (value === 'all' || value === 'editing' || value === 'converted') statusFilter.value = value
}
const selectedIds = shallowRef<string[]>([])
const bulkConfirmOpen = ref(false)
const bulkNotice = ref('')

const filteredEntries = computed(() => {
  const term = search.value.trim().toLocaleLowerCase('de')
  return props.entries.filter((row) => {
    const isConverted = Boolean(row.course_run_id)
    if (statusFilter.value === 'editing' && (isConverted || row.state !== 'editing')) return false
    if (statusFilter.value === 'converted' && !isConverted) return false
    if (!term) return true
    return (row.title || 'Ohne Titel').toLocaleLowerCase('de').includes(term)
  })
})

const selectableEditing = computed(() =>
  filteredEntries.value.filter((row) => !row.course_run_id && row.state === 'editing'),
)
const selectedEditingRows = computed(() => {
  const set = new Set(selectedIds.value)
  return props.entries.filter((row) => set.has(row.id) && !row.course_run_id && row.state === 'editing')
})

function toggleSelect(id: string, checked: boolean) {
  selectedIds.value = checked
    ? selectedIds.value.includes(id)
      ? selectedIds.value
      : [...selectedIds.value, id]
    : selectedIds.value.filter((item) => item !== id)
  bulkConfirmOpen.value = false
}

function selectAllEditing() {
  selectedIds.value = selectableEditing.value.map((row) => row.id)
  bulkConfirmOpen.value = false
}

function clearSelection() {
  selectedIds.value = []
  bulkConfirmOpen.value = false
  pendingBulkQueue.ids = []
  pendingBulkQueue.lastId = ''
  pendingBulkQueue.expiresAt = 0
}

function startBulkDiscard() {
  const targets = selectedEditingRows.value
  if (!targets.length || props.busy) return
  bulkConfirmOpen.value = false
  bulkNotice.value = ''
  const [first, ...rest] = targets
  if (!first) return
  pendingBulkQueue.ids = rest.map((row) => row.id)
  pendingBulkQueue.lastId = first.id
  pendingBulkQueue.expiresAt = Date.now() + 30_000
  emit('discardConfirm', first)
}

onMounted(() => {
  if (!pendingBulkQueue.ids.length || Date.now() > pendingBulkQueue.expiresAt) {
    pendingBulkQueue.ids = []
    pendingBulkQueue.lastId = ''
    pendingBulkQueue.expiresAt = 0
    return
  }
  const previousStillEditing = props.entries.some(
    (row) => row.id === pendingBulkQueue.lastId && row.state === 'editing' && !row.course_run_id,
  )
  if (previousStillEditing) {
    bulkNotice.value = 'Sammel-Verwerfen gestoppt: Ein Entwurf konnte nicht entfernt werden.'
    pendingBulkQueue.ids = []
    pendingBulkQueue.lastId = ''
    pendingBulkQueue.expiresAt = 0
    return
  }
  const nextRow = props.entries.find(
    (row) => pendingBulkQueue.ids.includes(row.id) && row.state === 'editing' && !row.course_run_id,
  )
  if (!nextRow) {
    pendingBulkQueue.ids = []
    pendingBulkQueue.lastId = ''
    pendingBulkQueue.expiresAt = 0
    return
  }
  pendingBulkQueue.ids = pendingBulkQueue.ids.filter((id) => id !== nextRow.id)
  pendingBulkQueue.lastId = nextRow.id
  pendingBulkQueue.expiresAt = Date.now() + 30_000
  emit('discardConfirm', nextRow)
})
</script>

<template>
  <div class="grid gap-4 text-sm">
    <div class="flex flex-wrap items-center gap-2">
      <UButton color="primary" variant="solid" class="rounded-full" :disabled="busy" @click="$emit('start')"
        >Neuen Kurs erstellen</UButton
      >
      <UButton
        v-if="selectableEditing.length"
        size="sm"
        color="neutral"
        variant="outline"
        class="rounded-full"
        :disabled="busy"
        @click="selectAllEditing"
      >
        Alle Entwürfe wählen ({{ selectableEditing.length }})
      </UButton>
    </div>
    <div v-if="entries.length" class="grid gap-2 sm:grid-cols-[minmax(0,1fr)_auto]">
      <SearchField v-model="search" label="Entwürfe durchsuchen" placeholder="Titel suchen" />
      <USelect
        :model-value="statusFilter"
        :items="statusFilterItems"
        aria-label="Entwurfsstatus filtern"
        @update:model-value="updateStatusFilter"
      />
    </div>
    <div
      v-if="selectedEditingRows.length"
      class="flex flex-wrap items-center justify-between gap-2 rounded-xl border border-hairline bg-surface-muted/40 px-3 py-2 text-xs"
      role="region"
      aria-label="Sammelaktionen für Entwürfe"
    >
      <span class="font-medium tabular-nums">{{ selectedEditingRows.length }} ausgewählt</span>
      <div class="flex flex-wrap gap-2">
        <UButton
          size="sm"
          color="error"
          variant="solid"
          class="rounded-full"
          :disabled="busy"
          @click="bulkConfirmOpen = true"
        >
          Auswahl verwerfen ({{ selectedEditingRows.length }})
        </UButton>
        <UButton
          size="sm"
          color="neutral"
          variant="ghost"
          class="rounded-full"
          :disabled="busy"
          @click="clearSelection"
        >
          Auswahl aufheben
        </UButton>
      </div>
    </div>
    <UAlert
      v-if="bulkConfirmOpen && selectedEditingRows.length"
      color="error"
      variant="subtle"
      role="alert"
      :description="`${selectedEditingRows.length} ausgewählte Entwürfe dauerhaft verwerfen?`"
    >
      <template #actions>
        <div class="flex flex-wrap gap-2">
          <UButton
            size="sm"
            color="error"
            variant="solid"
            class="rounded-full"
            :disabled="busy"
            @click="startBulkDiscard"
          >
            Endgültig verwerfen ({{ selectedEditingRows.length }})
          </UButton>
          <UButton
            size="sm"
            color="neutral"
            variant="outline"
            class="rounded-full"
            :disabled="busy"
            @click="bulkConfirmOpen = false"
          >
            Abbrechen
          </UButton>
        </div>
      </template>
    </UAlert>
    <UAlert v-if="bulkNotice" color="warning" variant="subtle" role="status" :description="bulkNotice" />
    <p v-if="!entries.length" class="text-muted-foreground">Keine gespeicherten Entwürfe.</p>
    <p v-else-if="!filteredEntries.length" class="text-muted-foreground">
      Keine Entwürfe entsprechen den Filtern.
    </p>
    <article v-for="row in filteredEntries" :key="row.id" class="grid gap-2 border-t border-hairline/80 pt-3">
      <div class="flex flex-wrap items-start justify-between gap-2">
        <div class="flex min-w-0 items-start gap-2">
          <UCheckbox
            v-if="!row.course_run_id && row.state === 'editing'"
            class="mt-0.5 shrink-0"
            :model-value="selectedIds.includes(row.id)"
            :disabled="busy"
            :aria-label="(row.title || 'Ohne Titel') + ' auswählen'"
            @update:model-value="toggleSelect(row.id, $event === true)"
          />
          <div class="min-w-0">
            <h3 class="wrap-anywhere font-semibold">{{ row.title || 'Ohne Titel' }}</h3>
            <p class="text-xs text-muted-foreground tabular-nums">
              {{ row.from_enquiry ? 'Anfrage · ' : '' }}{{ new Date(row.updated_at).toLocaleString('de-DE') }}
            </p>
          </div>
        </div>
        <UBadge :color="row.course_run_id ? 'success' : 'neutral'" variant="subtle">
          {{ row.course_run_id ? 'Umgewandelt' : 'In Bearbeitung' }}
        </UBadge>
      </div>
      <div class="flex flex-wrap gap-2">
        <UButton
          v-if="row.course_run_id"
          size="sm"
          color="primary"
          variant="solid"
          class="rounded-full"
          :disabled="busy"
          @click="$emit('openCourse', row.course_run_id)"
          >Kurs öffnen</UButton
        >
        <template v-else-if="row.state === 'editing'">
          <UButton
            size="sm"
            color="primary"
            variant="solid"
            class="rounded-full"
            :disabled="busy"
            @click="$emit('continue', row.id)"
            >Fortsetzen</UButton
          >
          <UButton
            v-if="!row.from_enquiry"
            size="sm"
            color="neutral"
            variant="outline"
            class="rounded-full"
            :disabled="busy"
            @click="$emit('duplicate', row)"
            >Duplizieren</UButton
          >
          <UButton
            size="sm"
            color="neutral"
            variant="ghost"
            class="rounded-full"
            :disabled="busy"
            @click="discard = row.id"
            >Verwerfen</UButton
          >
        </template>
      </div>
      <UAlert
        v-if="discard === row.id"
        color="error"
        variant="subtle"
        role="alert"
        description="Diesen Entwurf dauerhaft verwerfen?"
      >
        <template #actions>
          <div class="flex flex-wrap gap-2">
            <UButton
              size="sm"
              color="error"
              variant="solid"
              class="rounded-full"
              :disabled="busy"
              @click="$emit('discardConfirm', row)"
              >Endgültig verwerfen</UButton
            >
            <UButton
              size="sm"
              color="neutral"
              variant="outline"
              class="rounded-full"
              :disabled="busy"
              @click="discard = ''"
              >Abbrechen</UButton
            >
          </div>
        </template>
      </UAlert>
    </article>
  </div>
</template>
