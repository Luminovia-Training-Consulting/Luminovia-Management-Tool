<script setup lang="ts">
import { computed, ref } from 'vue'
import SearchField from '~/components/atoms/SearchField.vue'
import ActiveFilterChips from '~/components/molecules/ActiveFilterChips.vue'
import type { FilterPreset } from '~/lib/saved-presets'
import { selectItem } from '~/lib/select-items'
import { portalCardClass } from '~/lib/tones'

type StatusFilter = 'all' | 'active' | 'archived'
type ExamFilter = 'all' | 'required' | 'optional'
type SortBy = 'title' | 'status' | 'owner'

interface TemplateFilterPreset {
  search: string
  status: StatusFilter
  exam: ExamFilter
  owner: string
  sort: SortBy
}

const props = defineProps<{
  canManage: boolean
  saving: boolean
  reviewing: boolean
  refreshing: boolean
  actorId: string
  search: string
  statusFilter: StatusFilter
  examFilter: ExamFilter
  ownerFilter: string
  sortBy: SortBy
  ownerOptions: readonly { id: string; name: string }[]
  hasPlatformTemplates: boolean
  activeFilters: readonly { key: string; label: string }[]
  filterPresets: readonly FilterPreset<TemplateFilterPreset>[]
}>()

const emit = defineEmits<{
  'update:search': [value: string]
  'update:statusFilter': [value: StatusFilter]
  'update:examFilter': [value: ExamFilter]
  'update:ownerFilter': [value: string]
  'update:sortBy': [value: SortBy]
  openNew: []
  removeFilter: [key: string]
  resetFilters: []
  savePreset: [name: string]
  applyPreset: [preset: FilterPreset<TemplateFilterPreset>]
  removePreset: [id: string]
}>()

const presetName = ref('')
const filterOpen = ref(false)

const statusFilterItems = [
  selectItem('Alle Status', 'all'),
  selectItem('Aktiv', 'active'),
  selectItem('Archiviert', 'archived'),
]
const examFilterItems = [
  selectItem('Alle Prüfungsarten', 'all'),
  selectItem('Mit Prüfung', 'required'),
  selectItem('Ohne Prüfung', 'optional'),
]
const ownerFilterItems = computed(() => [
  selectItem('Alle Eigentümer', 'all'),
  ...(props.hasPlatformTemplates ? [selectItem('Plattform', 'platform')] : []),
  ...props.ownerOptions.map((owner) => selectItem(owner.name, owner.id)),
])
const sortFilterItems = [
  selectItem('Titel (A–Z)', 'title'),
  selectItem('Status', 'status'),
  selectItem('Eigentümer', 'owner'),
]

const popoverFilterCount = computed(() => {
  let count = 0
  if (props.statusFilter !== 'all') count++
  if (props.examFilter !== 'all') count++
  if (props.ownerFilter !== 'all') count++
  if (props.sortBy !== 'title') count++
  return count
})

function onSavePreset() {
  const trimmed = presetName.value.trim()
  if (!trimmed || !props.actorId) return
  emit('savePreset', trimmed)
  presetName.value = ''
}

function onApplyPreset(preset: FilterPreset<TemplateFilterPreset>) {
  emit('applyPreset', preset)
  filterOpen.value = false
}
</script>

<template>
  <UCard :class="portalCardClass({ accent: 'lilac' })" :ui="{ body: 'grid gap-3 p-4' }">
    <div v-if="canManage" class="flex flex-wrap items-center gap-2">
      <UButton
        type="button"
        color="primary"
        variant="solid"
        icon="i-lucide-plus"
        class="rounded-full bg-linear-110 from-brand to-brand-deep text-white shadow-sm shadow-brand/25 hover:shadow-md hover:brightness-110"
        :disabled="saving || reviewing"
        @click="emit('openNew')"
      >
        Vorlage anlegen
      </UButton>
      <UButton
        to="/courses/exchange"
        color="neutral"
        variant="outline"
        size="sm"
        icon="i-lucide-file-json"
        class="rounded-full"
      >
        JSON-Import / Export
      </UButton>
    </div>
    <div class="flex flex-wrap items-center gap-2.5">
      <SearchField
        :model-value="search"
        class="min-w-0 flex-1 basis-64"
        label="Geladene Vorlagen durchsuchen"
        placeholder="Titel, Beschreibung oder Eigentümer"
        @update:model-value="emit('update:search', $event)"
      />
      <UPopover
        v-model:open="filterOpen"
        :content="{ align: 'end', side: 'bottom', sideOffset: 6 }"
        :ui="{ content: 'w-80 sm:w-96 max-w-[calc(100vw-2rem)] p-4' }"
      >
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
                class="min-h-0 h-auto px-2 py-1 text-xs"
                @click="emit('resetFilters')"
              >
                Zurücksetzen
              </UButton>
            </div>
            <label class="grid gap-1 text-xs font-medium text-muted-foreground">
              Status
              <USelect
                :model-value="statusFilter"
                :items="statusFilterItems"
                value-key="value"
                label-key="label"
                aria-label="Status filtern"
                class="w-full"
                @update:model-value="emit('update:statusFilter', String($event ?? 'all') as StatusFilter)"
              />
            </label>
            <label class="grid gap-1 text-xs font-medium text-muted-foreground">
              Prüfung
              <USelect
                :model-value="examFilter"
                :items="examFilterItems"
                value-key="value"
                label-key="label"
                aria-label="Prüfung filtern"
                class="w-full"
                @update:model-value="emit('update:examFilter', String($event ?? 'all') as ExamFilter)"
              />
            </label>
            <label class="grid gap-1 text-xs font-medium text-muted-foreground">
              Eigentümer
              <USelect
                :model-value="ownerFilter"
                :items="ownerFilterItems"
                value-key="value"
                label-key="label"
                aria-label="Eigentümer filtern"
                class="w-full"
                @update:model-value="emit('update:ownerFilter', String($event ?? 'all'))"
              />
            </label>
            <label class="grid gap-1 text-xs font-medium text-muted-foreground">
              Sortierung
              <USelect
                :model-value="sortBy"
                :items="sortFilterItems"
                value-key="value"
                label-key="label"
                aria-label="Sortierung"
                class="w-full"
                @update:model-value="emit('update:sortBy', String($event ?? 'title') as SortBy)"
              />
            </label>
            <div v-if="actorId" class="grid gap-2 border-t border-hairline/70 pt-3">
              <p class="flex items-center gap-1.5 text-xs font-semibold text-muted-foreground">
                <UIcon name="i-lucide-bookmark" class="size-3.5" aria-hidden="true" />
                Gespeicherte Ansichten
              </p>
              <form class="flex items-center gap-1.5" @submit.prevent="onSavePreset">
                <UInput
                  :model-value="presetName"
                  placeholder="Name der Ansicht"
                  maxlength="80"
                  aria-label="Filteransicht benennen"
                  class="min-w-0 flex-1 text-xs"
                  @update:model-value="presetName = String($event ?? '')"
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
              <p v-if="!filterPresets.length" class="text-xs text-muted-foreground">
                Noch keine gespeicherten Filteransichten.
              </p>
              <div v-else class="flex flex-wrap gap-1.5">
                <div
                  v-for="preset in filterPresets"
                  :key="preset.id"
                  class="inline-flex items-center gap-0.5 rounded-full border border-hairline bg-surface-muted/40 py-0.5 pl-2 pr-1"
                >
                  <UButton
                    type="button"
                    size="sm"
                    color="neutral"
                    variant="ghost"
                    class="min-h-0 h-6 rounded-full px-1.5 text-xs"
                    @click="onApplyPreset(preset)"
                  >
                    {{ preset.name }}
                  </UButton>
                  <UButton
                    type="button"
                    size="xs"
                    color="neutral"
                    variant="ghost"
                    square
                    icon="i-lucide-x"
                    class="min-h-0 size-5 rounded-full"
                    :aria-label="preset.name + ' löschen'"
                    @click="emit('removePreset', preset.id)"
                  />
                </div>
              </div>
            </div>
          </div>
        </template>
      </UPopover>
    </div>
    <div v-if="activeFilters.length || refreshing" class="flex flex-wrap items-center gap-2">
      <ActiveFilterChips
        :chips="activeFilters"
        @remove="emit('removeFilter', $event)"
        @reset="emit('resetFilters')"
      />
      <UBadge v-if="refreshing" color="neutral" variant="subtle">Aktualisiert …</UBadge>
    </div>
  </UCard>
</template>
