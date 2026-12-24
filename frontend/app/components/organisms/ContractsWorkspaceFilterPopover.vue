<script setup lang="ts">
import { computed } from 'vue'
import type { FilterPreset } from '~/lib/saved-presets'

type StatusFilter = 'all' | 'active' | 'expiring' | 'inactive' | 'expired'
type KindFilter = 'all' | 'master' | 'addendum'
type AckFilter = 'all' | 'acknowledged' | 'pending'
type SortBy = 'newest' | 'oldest' | 'title' | 'expiry' | 'person'

interface ContractFilterPreset {
  query: string
  statusFilter: StatusFilter
  kindFilter: KindFilter
  ackFilter: AckFilter
  sortBy: SortBy
  mine: boolean
}

const props = defineProps<{
  open: boolean
  popoverFilterCount: number
  statusFilter: StatusFilter
  kindFilter: KindFilter
  ackFilter: AckFilter
  sortBy: SortBy
  busy: boolean
  hasUser: boolean
  presetName: string
  presets: readonly FilterPreset<ContractFilterPreset>[]
}>()

const emit = defineEmits<{
  'update:open': [value: boolean]
  'update:statusFilter': [value: StatusFilter]
  'update:kindFilter': [value: KindFilter]
  'update:ackFilter': [value: AckFilter]
  'update:sortBy': [value: SortBy]
  'update:presetName': [value: string]
  resetAllFilters: []
  savePreset: []
  applyPreset: [preset: FilterPreset<ContractFilterPreset>]
  removePreset: [id: string]
}>()

const openModel = computed({
  get: () => props.open,
  set: (value: boolean) => emit('update:open', value),
})

const presetNameModel = computed({
  get: () => props.presetName,
  set: (value: string) => emit('update:presetName', value),
})

const statusFilterItems = [
  { label: 'Alle Status', value: 'all' },
  { label: 'Aktiv', value: 'active' },
  { label: 'Bald ablaufend (≤ 30 Tage)', value: 'expiring' },
  { label: 'Inaktiv / Abgelaufen', value: 'inactive' },
  { label: 'Nur abgelaufen', value: 'expired' },
]

const kindFilterItems = [
  { label: 'Alle Arten', value: 'all' },
  { label: 'Hauptvertrag', value: 'master' },
  { label: 'Nachtrag', value: 'addendum' },
]

const ackFilterItems = [
  { label: 'Alle Bestätigungen', value: 'all' },
  { label: 'Bestätigt', value: 'acknowledged' },
  { label: 'Ausstehend', value: 'pending' },
]

const sortByItems = [
  { label: 'Neueste zuerst', value: 'newest' },
  { label: 'Älteste zuerst', value: 'oldest' },
  { label: 'Titel (A–Z)', value: 'title' },
  { label: 'Ablaufdatum', value: 'expiry' },
  { label: 'Person (A–Z)', value: 'person' },
]

function onStatusFilterChange(value: unknown) {
  if (
    value === 'all' ||
    value === 'active' ||
    value === 'expiring' ||
    value === 'inactive' ||
    value === 'expired'
  ) {
    emit('update:statusFilter', value)
  }
}

function onKindFilterChange(value: unknown) {
  if (value === 'all' || value === 'master' || value === 'addendum') {
    emit('update:kindFilter', value)
  }
}

function onAckFilterChange(value: unknown) {
  if (value === 'all' || value === 'acknowledged' || value === 'pending') {
    emit('update:ackFilter', value)
  }
}

function onSortByChange(value: unknown) {
  if (
    value === 'newest' ||
    value === 'oldest' ||
    value === 'title' ||
    value === 'expiry' ||
    value === 'person'
  ) {
    emit('update:sortBy', value)
  }
}
</script>
<template>
  <UPopover
    v-model:open="openModel"
    :content="{ align: 'end', sideOffset: 6 }"
    :ui="{ content: 'w-80 sm:w-96 p-4' }"
  >
    <UButton
      type="button"
      :color="popoverFilterCount > 0 ? 'primary' : 'neutral'"
      :variant="popoverFilterCount > 0 ? 'soft' : 'outline'"
      size="sm"
      icon="i-lucide-sliders-horizontal"
      class="shrink-0 gap-1.5 rounded-full"
      :aria-expanded="open"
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
            class="min-h-auto px-2 py-1 text-xs"
            @click="emit('resetAllFilters')"
          >
            Zurücksetzen
          </UButton>
        </div>
        <label class="grid gap-1 text-xs font-medium text-muted-foreground">
          Status
          <USelect
            :model-value="statusFilter"
            :items="statusFilterItems"
            aria-label="Vertragsstatus filtern"
            :disabled="busy"
            @update:model-value="onStatusFilterChange"
          />
        </label>
        <label class="grid gap-1 text-xs font-medium text-muted-foreground">
          Art
          <USelect
            :model-value="kindFilter"
            :items="kindFilterItems"
            aria-label="Vertragsart filtern"
            :disabled="busy"
            @update:model-value="onKindFilterChange"
          />
        </label>
        <label class="grid gap-1 text-xs font-medium text-muted-foreground">
          Bestätigung
          <USelect
            :model-value="ackFilter"
            :items="ackFilterItems"
            aria-label="Bestätigungsstatus filtern"
            :disabled="busy"
            @update:model-value="onAckFilterChange"
          />
        </label>
        <label class="grid gap-1 text-xs font-medium text-muted-foreground">
          Sortierung
          <USelect
            :model-value="sortBy"
            :items="sortByItems"
            aria-label="Verträge sortieren"
            :disabled="busy"
            @update:model-value="onSortByChange"
          />
        </label>
        <div v-if="hasUser" class="grid gap-2 border-t border-hairline/70 pt-3">
          <p class="flex items-center gap-1.5 text-xs font-semibold text-muted-foreground">
            <UIcon name="i-lucide-bookmark" class="size-3.5" aria-hidden="true" />
            Gespeicherte Ansichten
          </p>
          <form class="flex items-center gap-1.5" @submit.prevent="emit('savePreset')">
            <UInput
              v-model="presetNameModel"
              placeholder="Name der Ansicht"
              aria-label="Name der Filteransicht"
              :maxlength="80"
              class="min-w-0 flex-1"
              :ui="{ base: 'min-h-8 h-8 text-xs' }"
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
          <div v-if="presets.length" class="flex flex-wrap gap-1.5">
            <div
              v-for="preset in presets"
              :key="preset.id"
              class="inline-flex items-center overflow-hidden rounded-full border border-hairline bg-surface-muted/40"
            >
              <UButton
                size="sm"
                color="neutral"
                variant="ghost"
                class="min-h-7 rounded-none px-2.5 text-xs"
                @click="emit('applyPreset', preset)"
              >
                {{ preset.name }}
              </UButton>
              <UButton
                size="sm"
                square
                color="neutral"
                variant="ghost"
                icon="i-lucide-x"
                class="min-h-7 size-7 rounded-none px-1.5 text-muted-foreground hover:text-danger"
                :aria-label="`Filteransicht ${preset.name} löschen`"
                @click="emit('removePreset', preset.id)"
              />
            </div>
          </div>
        </div>
      </div>
    </template>
  </UPopover>
</template>
