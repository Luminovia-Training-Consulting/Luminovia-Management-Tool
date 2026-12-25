<script setup lang="ts">
import { computed, ref } from 'vue'
import { offerFilters, phaseFilters, type CourseSortKey } from '~/lib/course-library'
import type { FilterPreset } from '~/lib/saved-presets'
import { fromSelectValue, selectItem } from '~/lib/select-items'

const props = defineProps<{
  lecturers: string[]
  companies: string[]
  presets?: readonly FilterPreset<unknown>[]
}>()

const status = defineModel<string>('status', { required: true })
const offer = defineModel<string>('offer', { required: true })
const lecturer = defineModel<string>('lecturer', { required: true })
const company = defineModel<string>('company', { required: true })
const phase = defineModel<string>('phase', { required: true })
const sort = defineModel<CourseSortKey>('sort', { default: 'date' })

const emit = defineEmits<{
  reset: []
  savePreset: [name: string]
  applyPreset: [id: string]
  deletePreset: [id: string]
}>()

const filterOpen = ref(false)
const presetName = ref('')

const lecturerItems = computed(() => [
  selectItem('Alle Dozenten', 'all'),
  ...props.lecturers.map((name) => selectItem(name, name)),
])
const companyItems = computed(() => [
  selectItem('Alle Unternehmen', 'all'),
  ...props.companies.map((name) => selectItem(name, name)),
])
const phaseItems = [
  selectItem('Alle Phasen', 'all'),
  ...Object.entries(phaseFilters).map(([key, label]) => selectItem(label, key)),
]
const offerItems = [
  selectItem('Alle Angebotsstatus', 'all'),
  ...Object.entries(offerFilters).map(([key, label]) => selectItem(label, key)),
]
const statusItems = [
  selectItem('Alle Status', 'all'),
  selectItem('Veröffentlicht', 'published'),
  selectItem('Entwurf', 'draft'),
  selectItem('Archiviert', 'archived'),
]
const sortItems = [
  selectItem('Startdatum (nächste zuerst)', 'date'),
  selectItem('Titel (A–Z)', 'title'),
  selectItem('Unternehmen (A–Z)', 'company'),
  selectItem('Status', 'status'),
]

const popoverFilterCount = computed(() => {
  let count = 0
  if (lecturer.value !== 'all') count++
  if (company.value !== 'all') count++
  if (phase.value !== 'all') count++
  if (offer.value !== 'all') count++
  if (status.value !== 'all') count++
  if (sort.value !== 'date') count++
  return count
})

function updateSort(value: unknown) {
  if (value === 'date' || value === 'title' || value === 'company' || value === 'status') {
    sort.value = value
  }
}

function submitPreset() {
  const trimmed = presetName.value.trim()
  if (!trimmed) return
  emit('savePreset', trimmed)
  presetName.value = ''
}
</script>

<template>
  <UPopover v-model:open="filterOpen" :content="{ align: 'end' }" :ui="{ content: 'w-80 p-4 sm:w-96' }">
    <UButton
      type="button"
      :color="popoverFilterCount > 0 ? 'primary' : 'neutral'"
      :variant="popoverFilterCount > 0 ? 'soft' : 'outline'"
      size="sm"
      icon="i-lucide-sliders-horizontal"
      class="shrink-0 gap-1.5 rounded-full"
      :aria-expanded="filterOpen"
    >
      Filter &amp; Sortierung
      <UBadge
        v-if="popoverFilterCount > 0"
        color="info"
        variant="subtle"
        class="ml-0.5 px-1.5 py-0 text-[0.65rem] tabular-nums"
      >
        {{ popoverFilterCount }}
      </UBadge>
    </UButton>
    <template #content>
      <div class="grid gap-3">
        <div class="flex items-center justify-between">
          <p class="text-sm font-semibold">Filter &amp; Sortierung</p>
          <UButton
            v-if="popoverFilterCount > 0"
            type="button"
            color="neutral"
            variant="ghost"
            size="sm"
            class="h-auto min-h-0 px-2 py-1 text-xs"
            @click="emit('reset')"
          >
            Zurücksetzen
          </UButton>
        </div>
        <label class="grid gap-1 text-xs font-medium text-muted">
          Dozent
          <USelect
            :model-value="lecturer"
            :items="lecturerItems"
            aria-label="Dozent"
            class="w-full"
            @update:model-value="lecturer = fromSelectValue($event)"
          />
        </label>
        <label class="grid gap-1 text-xs font-medium text-muted">
          Unternehmen
          <USelect
            :model-value="company"
            :items="companyItems"
            aria-label="Unternehmen"
            class="w-full"
            @update:model-value="company = fromSelectValue($event)"
          />
        </label>
        <label class="grid gap-1 text-xs font-medium text-muted">
          Phase
          <USelect
            :model-value="phase"
            :items="phaseItems"
            aria-label="Phase"
            class="w-full"
            @update:model-value="phase = fromSelectValue($event)"
          />
        </label>
        <label class="grid gap-1 text-xs font-medium text-muted">
          Angebotsstatus
          <USelect
            :model-value="offer"
            :items="offerItems"
            aria-label="Angebotsstatus"
            class="w-full"
            @update:model-value="offer = fromSelectValue($event)"
          />
        </label>
        <label class="grid gap-1 text-xs font-medium text-muted">
          Kursstatus
          <USelect
            :model-value="status"
            :items="statusItems"
            aria-label="Kursstatus"
            class="w-full"
            @update:model-value="status = fromSelectValue($event)"
          />
        </label>
        <label class="grid gap-1 text-xs font-medium text-muted">
          Sortierung
          <USelect
            :model-value="sort"
            :items="sortItems"
            aria-label="Kurse sortieren"
            class="w-full"
            @update:model-value="updateSort"
          />
        </label>
        <div class="grid gap-2 border-t border-hairline/70 pt-3">
          <p class="flex items-center gap-1.5 text-xs font-semibold text-muted">
            <UIcon name="i-lucide-bookmark" class="size-3.5" aria-hidden="true" />
            Gespeicherte Ansichten
          </p>
          <form class="flex items-center gap-1.5" @submit.prevent="submitPreset">
            <UInput
              v-model="presetName"
              placeholder="Name der Ansicht"
              :maxlength="80"
              aria-label="Filteransicht benennen"
              class="min-w-0 flex-1"
              :ui="{ base: 'h-8 min-h-8 text-xs' }"
            />
            <UButton
              type="submit"
              size="sm"
              color="neutral"
              variant="outline"
              class="rounded-full"
              :disabled="!presetName.trim()"
            >
              Speichern
            </UButton>
          </form>
          <div v-if="presets?.length" class="flex flex-wrap gap-1.5">
            <div
              v-for="preset in presets"
              :key="preset.id"
              class="inline-flex items-center gap-0.5 rounded-full border border-hairline bg-surface-muted/40 pl-2 pr-1 py-0.5"
            >
              <UButton
                type="button"
                size="sm"
                color="neutral"
                variant="ghost"
                class="h-6 min-h-6 rounded-full px-1.5 text-xs"
                @click="emit('applyPreset', preset.id)"
              >
                {{ preset.name }}
              </UButton>
              <UButton
                type="button"
                square
                size="xs"
                color="neutral"
                variant="ghost"
                icon="i-lucide-x"
                class="size-5 min-h-5 rounded-full"
                :aria-label="preset.name + ' löschen'"
                @click="emit('deletePreset', preset.id)"
              />
            </div>
          </div>
        </div>
      </div>
    </template>
  </UPopover>
</template>
