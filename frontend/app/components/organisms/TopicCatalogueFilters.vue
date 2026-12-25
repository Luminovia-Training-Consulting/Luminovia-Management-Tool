<script setup lang="ts">
import SearchField from '~/components/atoms/SearchField.vue'
import type {
  TopicHierarchyFilter,
  TopicSortOption,
  TopicUsageFilter,
} from '~/composables/topics/useTopicCatalogue'
import { fromSelectValue, toSelectValue, type PortalSelectItem } from '~/lib/select-items'

defineProps<{
  manage: boolean
  search: string
  kind: string
  hierarchy: TopicHierarchyFilter
  usage: TopicUsageFilter
  sortBy: TopicSortOption
  archived: boolean
  filterOpen: boolean
  popoverFilterCount: number
  refreshing: boolean
  activeFilters: readonly { key: string; label: string; clear: () => void }[]
  kindFilterItems: readonly PortalSelectItem[]
  hierarchyFilterItems: readonly PortalSelectItem[]
  usageFilterItems: readonly PortalSelectItem[]
  sortFilterItems: readonly PortalSelectItem[]
}>()

const emit = defineEmits<{
  'update:search': [value: string]
  'update:kind': [value: string]
  'update:hierarchy': [value: TopicHierarchyFilter]
  'update:usage': [value: TopicUsageFilter]
  'update:sortBy': [value: TopicSortOption]
  'update:archived': [value: boolean]
  'update:filterOpen': [value: boolean]
  resetAll: []
}>()
</script>

<template>
  <div class="flex flex-wrap items-center gap-3">
    <SearchField
      :model-value="search"
      class="min-w-0 flex-1 basis-52"
      label="Katalog durchsuchen"
      placeholder="Name oder Alias"
      maxlength="120"
      @update:model-value="emit('update:search', String($event ?? ''))"
    />
    <UPopover
      :open="filterOpen"
      :content="{ align: 'end', side: 'bottom', sideOffset: 6 }"
      :ui="{ content: 'w-80 sm:w-96 max-w-[calc(100vw-2rem)] p-4' }"
      @update:open="emit('update:filterOpen', $event)"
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
              class="min-h-11 h-auto px-2 py-1 text-xs lg:min-h-0"
              @click="emit('resetAll')"
            >
              Zurücksetzen
            </UButton>
          </div>
          <label class="grid gap-1 text-xs font-medium text-muted">
            Art
            <USelect
              :model-value="toSelectValue(kind)"
              :items="[...kindFilterItems]"
              value-key="value"
              label-key="label"
              aria-label="Art filtern"
              class="w-full"
              @update:model-value="emit('update:kind', fromSelectValue($event))"
            />
          </label>
          <label class="grid gap-1 text-xs font-medium text-muted">
            Ebene
            <USelect
              :model-value="hierarchy"
              :items="[...hierarchyFilterItems]"
              value-key="value"
              label-key="label"
              aria-label="Ebene filtern"
              class="w-full"
              @update:model-value="emit('update:hierarchy', String($event ?? 'all') as TopicHierarchyFilter)"
            />
          </label>
          <label class="grid gap-1 text-xs font-medium text-muted">
            Verwendung
            <USelect
              :model-value="usage"
              :items="[...usageFilterItems]"
              value-key="value"
              label-key="label"
              aria-label="Verwendung filtern"
              class="w-full"
              @update:model-value="emit('update:usage', String($event ?? 'all') as TopicUsageFilter)"
            />
          </label>
          <label class="grid gap-1 text-xs font-medium text-muted">
            Sortierung
            <USelect
              :model-value="sortBy"
              :items="[...sortFilterItems]"
              value-key="value"
              label-key="label"
              aria-label="Sortierung"
              class="w-full"
              @update:model-value="emit('update:sortBy', String($event ?? 'name-asc') as TopicSortOption)"
            />
          </label>
          <UCheckbox
            v-if="manage"
            :model-value="archived"
            label="Mit Archiv"
            @update:model-value="emit('update:archived', $event === true)"
          />
        </div>
      </template>
    </UPopover>
  </div>
  <div v-if="activeFilters.length || refreshing" class="flex flex-wrap items-center gap-1.5">
    <UButton
      v-for="pill in activeFilters"
      :key="pill.key"
      type="button"
      size="sm"
      color="neutral"
      variant="soft"
      trailing-icon="i-lucide-x"
      class="min-h-11 gap-1 rounded-full px-2.5 text-xs lg:h-7 lg:min-h-0"
      @click="pill.clear()"
    >
      {{ pill.label }}
    </UButton>
    <UButton
      v-if="activeFilters.length > 1"
      type="button"
      size="sm"
      color="neutral"
      variant="ghost"
      class="min-h-11 rounded-full px-2.5 text-xs lg:h-7 lg:min-h-0"
      @click="emit('resetAll')"
    >
      Filter zurücksetzen
    </UButton>
    <UBadge v-if="refreshing" color="neutral" variant="subtle">Aktualisiert …</UBadge>
  </div>
</template>
