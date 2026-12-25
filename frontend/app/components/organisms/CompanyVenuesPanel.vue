<script setup lang="ts">
import { computed, defineAsyncComponent, onBeforeUnmount, ref, shallowRef, watch } from 'vue'
import PortalToggleGroup, { type ToggleGroupChoice } from '~/components/atoms/PortalToggleGroup.vue'
import SearchField from '~/components/atoms/SearchField.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import { useSelection } from '~/composables/useSelection'
import { locationLabel, type VenueDraft } from '~/lib/course-delivery'
import type { Venue } from '../../../shared/courses/delivery-schema'

const CourseVenueForm = defineAsyncComponent(() => import('~/components/organisms/CourseVenueForm.vue'))

const props = defineProps<{
  venues: readonly Venue[]
  loading: boolean
  error: 'unavailable' | 'denied' | undefined
  venueForm: VenueDraft | undefined
  editingVenue: Venue | undefined
  busy: boolean
  notice: string
  formError: string
}>()

const emit = defineEmits<{
  'update:venueForm': [value: VenueDraft | undefined]
  start: [venue?: Venue]
  cancel: []
  save: []
  reload: []
  setDefault: [venue: Venue]
  toggleArchive: [venue: Venue]
}>()

const search = ref('')
const statusFilter = ref<'all' | 'active' | 'archived'>('all')
const selection = useSelection()
const shiftPressed = ref(false)
const confirmDialog = shallowRef<{ mode: 'archive' | 'restore'; targets: Venue[] }>()
const bulkQueue = shallowRef<Venue[]>([])
const bulkActive = ref(false)
const bulkTotal = ref(0)
const bulkDone = ref(0)

const statusItems = computed<ToggleGroupChoice[]>(() => {
  const activeCount = props.venues.filter((venue) => !venue.archived_at).length
  const archivedCount = props.venues.filter((venue) => Boolean(venue.archived_at)).length
  return [
    { value: 'active', label: `Aktiv (${activeCount})` },
    { value: 'archived', label: `Archiviert (${archivedCount})` },
    { value: 'all', label: `Alle (${props.venues.length})` },
  ]
})

const filteredVenues = computed(() => {
  const term = search.value.trim().toLocaleLowerCase('de')
  return props.venues.filter((venue) => {
    if (statusFilter.value === 'active' && venue.archived_at) return false
    if (statusFilter.value === 'archived' && !venue.archived_at) return false
    if (!term) return true
    return [
      locationLabel(venue.details),
      venue.details.street,
      venue.details.postal_code,
      venue.details.city,
      venue.details.country,
      venue.details.room,
    ].some((value) => value?.toLocaleLowerCase('de').includes(term))
  })
})
const filteredIds = computed(() => filteredVenues.value.map((venue) => venue.id))
const selectedVenues = computed(() => {
  const idSet = selection.selectedSet.value
  return filteredVenues.value.filter((venue) => idSet.has(venue.id))
})
const selectedActiveVenues = computed(() => selectedVenues.value.filter((venue) => !venue.archived_at))
const selectedArchivedVenues = computed(() =>
  selectedVenues.value.filter((venue) => Boolean(venue.archived_at)),
)

watch([search, statusFilter, () => props.venues], () => {
  const allowed = new Set(filteredIds.value)
  const pruned = selection.selected.value.filter((id) => allowed.has(id))
  if (pruned.length !== selection.count.value) selection.setAll(pruned)
})

function onStatusChange(value: unknown) {
  if (value === 'all' || value === 'active' || value === 'archived') statusFilter.value = value
}

function toggleSelect(id: string, checked: boolean) {
  const withShift = shiftPressed.value
  shiftPressed.value = false
  selection.toggle(id, { checked, shiftKey: withShift, orderedIds: filteredIds.value })
}

function requestArchive(venues: Venue[]) {
  const targets = venues.filter((venue) => !venue.archived_at)
  if (!targets.length || props.busy || bulkActive.value) return
  confirmDialog.value = { mode: 'archive', targets }
}

function requestRestore(venues: Venue[]) {
  const targets = venues.filter((venue) => Boolean(venue.archived_at))
  if (!targets.length || props.busy || bulkActive.value) return
  confirmDialog.value = { mode: 'restore', targets }
}

function startQueue(targets: Venue[]) {
  const [first, ...rest] = targets
  if (!first) return
  bulkActive.value = true
  bulkTotal.value = targets.length
  bulkDone.value = 0
  bulkQueue.value = rest
  emit('toggleArchive', first)
}

function confirmAction() {
  const dialog = confirmDialog.value
  confirmDialog.value = undefined
  if (!dialog?.targets.length) return
  if (dialog.targets.length === 1) {
    emit('toggleArchive', dialog.targets[0]!)
    selection.toggle(dialog.targets[0]!.id, false)
    return
  }
  startQueue(dialog.targets)
}

function resetQueue() {
  bulkActive.value = false
  bulkQueue.value = []
  bulkTotal.value = 0
  bulkDone.value = 0
}

watch(
  () => props.busy,
  (isBusy, wasBusy) => {
    if (!bulkActive.value || !wasBusy || isBusy) return
    if (props.formError) {
      resetQueue()
      return
    }
    bulkDone.value++
    const [next, ...rest] = bulkQueue.value
    bulkQueue.value = rest
    if (next) {
      emit('toggleArchive', next)
    } else {
      resetQueue()
      selection.clear()
    }
  },
)

onBeforeUnmount(resetQueue)
</script>

<template>
  <section class="grid min-w-0 gap-3 text-sm" aria-label="Standorte">
    <div class="flex flex-wrap items-center justify-between gap-2">
      <h3 class="font-semibold">Standorte</h3>
      <UButton
        v-if="!venueForm"
        size="sm"
        color="neutral"
        variant="outline"
        icon="i-lucide-plus"
        :disabled="busy || bulkActive"
        @click="emit('start')"
      >
        Neuer Standort
      </UButton>
    </div>
    <UAlert v-if="notice" color="success" variant="subtle" role="status" :description="notice" />
    <UAlert v-if="formError" color="error" variant="subtle" role="alert" :description="formError" />
    <UAlert
      v-if="bulkActive && bulkTotal > 1"
      color="info"
      variant="subtle"
      role="status"
      :description="`Bearbeite Standorte: ${Math.min(bulkDone + 1, bulkTotal)} / ${bulkTotal} …`"
    />
    <CourseVenueForm
      v-if="venueForm"
      :model-value="venueForm"
      :busy="busy || bulkActive"
      :editing="Boolean(editingVenue)"
      @update:model-value="emit('update:venueForm', $event)"
      @save="emit('save')"
      @cancel="emit('cancel')"
    />
    <template v-else>
      <div v-if="venues.length" class="flex flex-wrap items-center gap-2">
        <SearchField
          v-model="search"
          class="w-full sm:min-w-48 sm:flex-1"
          label="Standorte durchsuchen"
          placeholder="Name, Straße, PLZ, Ort oder Raum"
        />
        <PortalToggleGroup
          :model-value="statusFilter"
          :items="statusItems"
          label="Standortstatus filtern"
          @update:model-value="onStatusChange"
        />
      </div>
      <div
        v-if="filteredVenues.length"
        class="flex flex-wrap items-center gap-2 rounded-xl border border-hairline/80 bg-surface-muted/35 px-3 py-2 text-xs"
        role="region"
        aria-label="Sammelaktionen für Standorte"
      >
        <span class="font-medium tabular-nums">{{ selectedVenues.length }} ausgewählt</span>
        <UButton
          size="sm"
          color="neutral"
          variant="outline"
          class="rounded-full"
          :disabled="busy || bulkActive || selectedVenues.length === filteredVenues.length"
          @click="selection.setAll(filteredIds)"
        >
          Alle auswählen
        </UButton>
        <UButton
          v-if="selectedVenues.length"
          size="sm"
          color="neutral"
          variant="ghost"
          class="rounded-full"
          :disabled="busy || bulkActive"
          @click="selection.clear()"
        >
          Auswahl aufheben
        </UButton>
        <UButton
          v-if="selectedActiveVenues.length"
          size="sm"
          color="neutral"
          variant="outline"
          class="rounded-full text-danger"
          :disabled="busy || bulkActive"
          @click="requestArchive(selectedActiveVenues)"
        >
          Archivieren ({{ selectedActiveVenues.length }})
        </UButton>
        <UButton
          v-if="selectedArchivedVenues.length"
          size="sm"
          color="neutral"
          variant="outline"
          class="rounded-full"
          :disabled="busy || bulkActive"
          @click="requestRestore(selectedArchivedVenues)"
        >
          Wiederherstellen ({{ selectedArchivedVenues.length }})
        </UButton>
      </div>
      <AsyncState v-if="loading" state="loading" />
      <AsyncState v-else-if="error" :state="error" @retry="emit('reload')" />
      <AsyncState
        v-else-if="!venues.length"
        state="empty"
        message="Noch keine Standorte für dieses Unternehmen hinterlegt."
      />
      <p v-else-if="!filteredVenues.length" class="text-sm text-muted">
        Keine Standorte für diesen Filter gefunden.
      </p>
      <ul v-else class="divide-y divide-hairline">
        <li v-for="venue in filteredVenues" :key="venue.id" class="grid gap-2 py-3 wrap-anywhere">
          <div class="flex flex-wrap items-center justify-between gap-2">
            <div class="flex min-w-0 flex-wrap items-center gap-2">
              <div class="shrink-0" @pointerdown.capture="shiftPressed = $event.shiftKey">
                <UCheckbox
                  :model-value="selection.has(venue.id)"
                  :disabled="busy || bulkActive"
                  :aria-label="(locationLabel(venue.details) || 'Standort') + ' auswählen'"
                  @update:model-value="toggleSelect(venue.id, $event === true)"
                />
              </div>
              <UIcon name="i-lucide-map-pin" class="size-4 shrink-0 text-muted" aria-hidden="true" />
              <strong class="font-medium">{{ locationLabel(venue.details) || 'Standort' }}</strong>
              <UBadge v-if="venue.is_default && !venue.archived_at" color="neutral" variant="subtle"
                >Standard</UBadge
              >
              <UBadge v-if="venue.archived_at" color="neutral" variant="outline">Archiviert</UBadge>
            </div>
            <div class="flex flex-wrap items-center gap-1">
              <UButton
                v-if="!venue.archived_at && !venue.is_default"
                size="sm"
                color="neutral"
                variant="outline"
                :disabled="busy || bulkActive"
                @click="emit('setDefault', venue)"
              >
                Als Standard-Standort
              </UButton>
              <UButton
                size="sm"
                color="neutral"
                variant="ghost"
                :disabled="busy || bulkActive"
                @click="emit('start', venue)"
              >
                Bearbeiten
              </UButton>
              <UButton
                v-if="!venue.archived_at"
                size="sm"
                color="neutral"
                variant="ghost"
                class="text-danger"
                :disabled="busy || bulkActive"
                @click="requestArchive([venue])"
              >
                Archivieren
              </UButton>
              <UButton
                v-else
                size="sm"
                color="neutral"
                variant="outline"
                :disabled="busy || bulkActive"
                @click="emit('toggleArchive', venue)"
              >
                Wiederherstellen
              </UButton>
            </div>
          </div>
          <p
            v-if="venue.details.street || venue.details.postal_code || venue.details.city"
            class="pl-7 text-xs text-muted"
          >
            {{
              [
                [venue.details.street, venue.details.house_number].filter(Boolean).join(' '),
                [venue.details.postal_code, venue.details.city].filter(Boolean).join(' '),
                venue.details.country,
              ]
                .filter(Boolean)
                .join(', ')
            }}
          </p>
        </li>
      </ul>
    </template>

    <UModal
      :open="Boolean(confirmDialog)"
      :title="confirmDialog?.mode === 'archive' ? 'Standort archivieren' : 'Standort wiederherstellen'"
      :description="
        confirmDialog?.targets.length === 1
          ? locationLabel(confirmDialog.targets[0]!.details) || 'Standort'
          : `${confirmDialog?.targets.length ?? 0} ausgewählte Standorte`
      "
      :dismissible="!busy"
      @update:open="!$event && (confirmDialog = undefined)"
    >
      <template #body>
        <div class="grid gap-3 text-sm">
          <UAlert
            :color="confirmDialog?.mode === 'archive' ? 'warning' : 'info'"
            variant="subtle"
            :description="
              confirmDialog?.mode === 'archive'
                ? 'Archivierte Standorte stehen bei neuen Kursplanungen nicht mehr als Standardauswahl zur Verfügung.'
                : 'Die ausgewählten Standorte werden wieder aktiviert.'
            "
          />
          <ul
            v-if="confirmDialog && confirmDialog.targets.length > 1"
            class="max-h-40 space-y-1 overflow-y-auto rounded-lg border border-hairline bg-surface-muted/40 p-3 text-xs"
          >
            <li v-for="venue in confirmDialog.targets" :key="venue.id">
              {{ locationLabel(venue.details) || 'Standort' }}
            </li>
          </ul>
        </div>
      </template>
      <template #footer>
        <div class="flex w-full flex-wrap justify-end gap-2">
          <UButton color="neutral" variant="outline" @click="confirmDialog = undefined">Abbrechen</UButton>
          <UButton
            :color="confirmDialog?.mode === 'archive' ? 'error' : 'primary'"
            variant="solid"
            @click="confirmAction"
          >
            {{
              confirmDialog?.mode === 'archive' ? 'Archivierung bestätigen' : 'Wiederherstellung bestätigen'
            }}
          </UButton>
        </div>
      </template>
    </UModal>
  </section>
</template>
