<script setup lang="ts">
import SearchField from '~/components/atoms/SearchField.vue'
import ActiveFilterChips, { type ActiveFilterChip } from '~/components/molecules/ActiveFilterChips.vue'
import type {
  ReadinessFilterPreset,
  ReadinessSortBy,
  ReadinessStatusFilter,
} from '~/composables/readiness/useReadinessList'
import { progressLabels } from '~/lib/course-readiness'
import type { FilterPreset } from '~/lib/saved-presets'
import { fromSelectValue, toSelectValue, type PortalSelectItem } from '~/lib/select-items'
import { portalCardClass } from '~/lib/tones'

defineProps<{
  hasValues: boolean
  hasRows: boolean
  actorId: string
  kpis: { total: number; ready: number; attention: number; blocked: number; completed: number }
  search: string
  statusFilter: ReadinessStatusFilter
  companyFilter: string
  responsibleFilter: string
  checkFilter: string
  own: boolean
  past: boolean
  sortBy: ReadinessSortBy
  filterOpen: boolean
  popoverFilterCount: number
  companyCount: number
  hasResponsibleOptions: boolean
  hasCheckOptions: boolean
  companyFilterItems: readonly PortalSelectItem[]
  responsibleFilterItems: readonly PortalSelectItem[]
  checkFilterItems: readonly PortalSelectItem[]
  sortByItems: readonly PortalSelectItem[]
  presetName: string
  filterPresets: readonly FilterPreset<ReadinessFilterPreset>[]
  selectionMode: boolean
  selectedCount: number
  hasExportableRows: boolean
  activeFilterChips: readonly ActiveFilterChip[]
}>()

const emit = defineEmits<{
  'update:search': [value: string]
  'update:companyFilter': [value: string]
  'update:responsibleFilter': [value: string]
  'update:checkFilter': [value: string]
  'update:own': [value: boolean]
  'update:past': [value: boolean]
  'update:filterOpen': [value: boolean]
  'update:presetName': [value: string]
  'update:selectionMode': [value: boolean]
  toggleStatus: [target: ReadinessStatusFilter]
  sortChange: [value: unknown]
  savePreset: []
  applyPreset: [preset: FilterPreset<ReadinessFilterPreset>]
  removePreset: [id: string]
  removeFilter: [key: string]
  resetFilters: []
  selectAll: []
  clearSelection: []
  exportCsv: [onlySelected: boolean]
  reload: []
}>()
</script>

<template>
  <UCard :class="portalCardClass({ accent: 'blue' })" :ui="{ body: 'grid gap-2.5 p-3 sm:p-4' }">
    <div v-if="hasValues" class="flex flex-wrap items-center gap-1.5" aria-label="Vorbereitungsstatus">
      <UButton
        size="sm"
        :color="statusFilter === 'all' ? 'primary' : 'neutral'"
        :variant="statusFilter === 'all' ? 'solid' : 'outline'"
        :aria-pressed="statusFilter === 'all'"
        class="min-h-7 h-7 rounded-full px-2.5 text-xs tabular-nums"
        @click="emit('toggleStatus', 'all')"
      >
        Gesamt: {{ kpis.total }}
      </UButton>
      <UButton
        size="sm"
        :color="statusFilter === 'ready' ? 'primary' : 'neutral'"
        :variant="statusFilter === 'ready' ? 'solid' : 'outline'"
        :aria-pressed="statusFilter === 'ready'"
        class="min-h-7 h-7 rounded-full px-2.5 text-xs tabular-nums"
        @click="emit('toggleStatus', 'ready')"
      >
        Bereit: {{ kpis.ready }}
      </UButton>
      <UButton
        size="sm"
        :color="statusFilter === 'attention_required' ? 'primary' : 'neutral'"
        :variant="statusFilter === 'attention_required' ? 'solid' : 'outline'"
        :aria-pressed="statusFilter === 'attention_required'"
        class="min-h-7 h-7 rounded-full px-2.5 text-xs tabular-nums"
        @click="emit('toggleStatus', 'attention_required')"
      >
        {{ progressLabels.attention_required }}: {{ kpis.attention }}
      </UButton>
      <UButton
        size="sm"
        :color="statusFilter === 'blocked' ? 'primary' : 'neutral'"
        :variant="statusFilter === 'blocked' ? 'solid' : 'outline'"
        :aria-pressed="statusFilter === 'blocked'"
        class="min-h-7 h-7 rounded-full px-2.5 text-xs tabular-nums"
        @click="emit('toggleStatus', 'blocked')"
      >
        Blockiert: {{ kpis.blocked }}
      </UButton>
      <UButton
        v-if="kpis.completed"
        size="sm"
        :color="statusFilter === 'completed' ? 'primary' : 'neutral'"
        :variant="statusFilter === 'completed' ? 'solid' : 'outline'"
        :aria-pressed="statusFilter === 'completed'"
        class="min-h-7 h-7 rounded-full px-2.5 text-xs tabular-nums"
        @click="emit('toggleStatus', 'completed')"
      >
        Abgeschlossen: {{ kpis.completed }}
      </UButton>
    </div>
    <div class="flex flex-wrap items-center gap-2">
      <SearchField
        :model-value="search"
        class="min-w-40 flex-1"
        label="Kurs oder Firma"
        placeholder="Kurs oder Firma suchen"
        @update:model-value="emit('update:search', String($event ?? ''))"
      />
      <UPopover
        :open="filterOpen"
        :content="{ align: 'end', sideOffset: 8 }"
        :ui="{ content: 'w-80 p-4 sm:w-96' }"
        @update:open="emit('update:filterOpen', $event)"
      >
        <UButton
          type="button"
          :color="popoverFilterCount > 0 ? 'primary' : 'neutral'"
          :variant="popoverFilterCount > 0 ? 'soft' : 'outline'"
          size="sm"
          icon="i-lucide-sliders-horizontal"
          class="min-h-9 shrink-0 gap-1.5 rounded-full"
          :aria-expanded="filterOpen"
        >
          Filter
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
            <div class="grid gap-2 border-b border-hairline/70 pb-3">
              <UCheckbox
                :model-value="own"
                label="Meine Kurse"
                @update:model-value="emit('update:own', $event === true)"
              />
              <UCheckbox
                :model-value="past"
                label="Vergangene einschließen"
                @update:model-value="emit('update:past', $event === true)"
              />
            </div>
            <label v-if="companyCount > 1" class="grid gap-1 text-xs font-medium text-muted">
              Unternehmen
              <USelect
                :model-value="toSelectValue(companyFilter)"
                :items="[...companyFilterItems]"
                value-key="value"
                label-key="label"
                aria-label="Unternehmen filtern"
                class="w-full"
                @update:model-value="emit('update:companyFilter', fromSelectValue($event))"
              />
            </label>
            <label v-if="hasResponsibleOptions" class="grid gap-1 text-xs font-medium text-muted">
              Offen bei
              <USelect
                :model-value="toSelectValue(responsibleFilter)"
                :items="[...responsibleFilterItems]"
                value-key="value"
                label-key="label"
                aria-label="Offen bei filtern"
                class="w-full"
                @update:model-value="emit('update:responsibleFilter', fromSelectValue($event))"
              />
            </label>
            <label v-if="hasCheckOptions" class="grid gap-1 text-xs font-medium text-muted">
              Prüfpunkt
              <USelect
                :model-value="toSelectValue(checkFilter)"
                :items="[...checkFilterItems]"
                value-key="value"
                label-key="label"
                aria-label="Prüfpunkt filtern"
                class="w-full"
                @update:model-value="emit('update:checkFilter', fromSelectValue($event))"
              />
            </label>
            <label class="grid gap-1 text-xs font-medium text-muted">
              Sortierung
              <USelect
                :model-value="toSelectValue(sortBy)"
                :items="[...sortByItems]"
                value-key="value"
                label-key="label"
                aria-label="Sortierung"
                class="w-full"
                @update:model-value="emit('sortChange', $event)"
              />
            </label>
            <div v-if="actorId" class="grid gap-2 border-t border-hairline/70 pt-3">
              <p class="flex items-center gap-1.5 text-xs font-semibold text-muted">
                <UIcon name="i-lucide-bookmark" class="size-3.5" aria-hidden="true" />
                Gespeicherte Ansichten
              </p>
              <form class="flex items-center gap-1.5" @submit.prevent="emit('savePreset')">
                <UInput
                  :model-value="presetName"
                  placeholder="Name der Ansicht"
                  :maxlength="80"
                  aria-label="Filteransicht benennen"
                  class="min-w-0 flex-1"
                  :ui="{ base: 'min-h-8 h-8 text-xs' }"
                  @update:model-value="emit('update:presetName', String($event ?? ''))"
                />
                <UButton
                  type="submit"
                  size="sm"
                  color="neutral"
                  variant="outline"
                  class="min-h-9 rounded-full"
                  :disabled="!presetName.trim()"
                >
                  Speichern
                </UButton>
              </form>
              <div v-if="filterPresets.length" class="flex flex-wrap gap-1.5">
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
                    class="min-h-6 h-6 rounded-full px-1.5 text-xs"
                    @click="emit('applyPreset', preset)"
                  >
                    {{ preset.name }}
                  </UButton>
                  <UButton
                    type="button"
                    size="xs"
                    square
                    color="neutral"
                    variant="ghost"
                    icon="i-lucide-x"
                    class="min-h-5 size-5 rounded-full"
                    :aria-label="preset.name + ' löschen'"
                    @click="emit('removePreset', preset.id)"
                  />
                </div>
              </div>
            </div>
          </div>
        </template>
      </UPopover>
      <UButton
        v-if="hasRows"
        :color="selectionMode ? 'primary' : 'neutral'"
        :variant="selectionMode ? 'solid' : 'outline'"
        size="sm"
        icon="i-lucide-check-square"
        class="min-h-9 rounded-full"
        :class="
          selectionMode
            ? 'btn-brand-gradient text-white shadow-sm shadow-brand/25 hover:shadow-md hover:brightness-110'
            : undefined
        "
        :aria-pressed="selectionMode"
        @click="emit('update:selectionMode', !selectionMode)"
      >
        Mehrfachauswahl
      </UButton>
      <UButton
        color="neutral"
        variant="outline"
        size="sm"
        icon="i-lucide-download"
        class="min-h-9 rounded-full"
        :disabled="!hasExportableRows"
        @click="emit('exportCsv', false)"
      >
        CSV-Export
      </UButton>
      <UButton
        color="primary"
        variant="soft"
        size="sm"
        square
        icon="i-lucide-refresh-cw"
        class="min-h-9 size-9 rounded-full"
        aria-label="Vorbereitung aktualisieren"
        @click="emit('reload')"
      />
    </div>
    <ActiveFilterChips
      :chips="[...activeFilterChips]"
      @remove="emit('removeFilter', $event)"
      @reset="emit('resetFilters')"
    />
    <div
      v-if="hasRows && (selectionMode || selectedCount > 0)"
      class="flex flex-wrap items-center gap-2 rounded-xl border border-hairline/70 bg-surface-muted/30 px-3 py-2 text-xs"
      role="region"
      aria-label="Mehrfachauswahl"
    >
      <span class="font-medium text-muted tabular-nums">{{ selectedCount }} ausgewählt</span>
      <UButton
        size="sm"
        color="neutral"
        variant="outline"
        class="min-h-9 rounded-full"
        @click="emit('selectAll')"
      >
        Alle auswählen
      </UButton>
      <UButton
        v-if="selectedCount"
        size="sm"
        color="neutral"
        variant="ghost"
        class="min-h-9 rounded-full"
        @click="emit('clearSelection')"
      >
        Auswahl aufheben
      </UButton>
      <UButton
        v-if="selectedCount"
        size="sm"
        color="neutral"
        variant="outline"
        icon="i-lucide-download"
        class="min-h-9 rounded-full"
        @click="emit('exportCsv', true)"
      >
        Auswahl CSV ({{ selectedCount }})
      </UButton>
    </div>
  </UCard>
</template>
