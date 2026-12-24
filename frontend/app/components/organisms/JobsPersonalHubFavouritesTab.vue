<script setup lang="ts">
import SearchField from '~/components/atoms/SearchField.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import type { FavouriteItem, FavouriteKind } from '~/lib/job-insights'
import type { JobError } from '~/lib/jobs'
import { portalCardClass } from '~/lib/tones'

type FavKindFilter = 'all' | FavouriteKind
type FavSort = 'label-asc' | 'label-desc' | 'kind' | 'newest'

const favSortItems: Array<{ label: string; value: FavSort }> = [
  { label: 'Name (A–Z)', value: 'label-asc' },
  { label: 'Name (Z–A)', value: 'label-desc' },
  { label: 'Nach Art', value: 'kind' },
  { label: 'Neueste zuerst', value: 'newest' },
]

const favFilterPills: ReadonlyArray<{ key: FavKindFilter; label: string }> = [
  { key: 'all', label: 'Alle' },
  { key: 'topic', label: 'Themen' },
  { key: 'organisation', label: 'Unternehmen' },
]

defineProps<{
  items: FavouriteItem[]
  filteredItems: FavouriteItem[]
  selectedItems: FavouriteItem[]
  selectedKeys: ReadonlySet<string>
  loaded: boolean
  loading: boolean
  searching: boolean
  error?: JobError
  favouritesFull: boolean
  favouritesLimit: number
  busyKey: string
  bulkBusy: boolean
  hasActiveFilters: boolean
}>()

const search = defineModel<string>('search', { required: true })
const kindFilter = defineModel<FavKindFilter>('kindFilter', { required: true })
const sort = defineModel<FavSort>('sort', { required: true })

const emit = defineEmits<{
  retry: []
  refresh: []
  exportCsv: [onlySelected: boolean]
  resetFilters: []
  setSelection: [key: string, selected: boolean]
  selectAll: []
  clearSelection: []
  bulkRemove: []
  removeFavourite: [kind: FavouriteKind, id: string, label: string]
}>()

function onSortChange(next: unknown) {
  if (next === 'label-asc' || next === 'label-desc' || next === 'kind' || next === 'newest') {
    sort.value = next
  }
}
</script>

<template>
  <div class="grid min-w-0 gap-5 pt-1">
    <AsyncState v-if="loading && !loaded" state="loading" />
    <AsyncState v-else-if="error" :state="error" @retry="emit('retry')" />
    <template v-else>
      <section class="grid min-w-0 gap-3" aria-label="Gespeicherte Favoriten">
        <div class="flex flex-wrap items-center justify-between gap-2">
          <div class="flex flex-wrap items-center gap-2">
            <h3 class="font-display text-sm font-semibold">Gespeicherte Favoriten</h3>
            <UBadge color="neutral" variant="soft">{{ items.length }}</UBadge>
          </div>
          <div class="flex flex-wrap items-center gap-2">
            <UButton
              v-if="filteredItems.length"
              color="neutral"
              variant="outline"
              size="sm"
              icon="i-lucide-download"
              class="rounded-full"
              @click="emit('exportCsv', false)"
            >
              CSV-Export
            </UButton>
            <UButton
              color="neutral"
              variant="outline"
              size="sm"
              class="rounded-full"
              :disabled="loading || searching || bulkBusy"
              @click="emit('refresh')"
            >
              Aktualisieren
            </UButton>
          </div>
        </div>

        <UAlert
          v-if="favouritesFull"
          color="warning"
          variant="subtle"
          role="status"
          :description="`Du hast die maximale Anzahl von ${favouritesLimit} Favoriten erreicht. Entferne zuerst einen Eintrag, um weitere hinzuzufügen.`"
        />

        <template v-if="items.length">
          <div class="grid min-w-0 gap-3 sm:grid-cols-[minmax(0,1fr)_auto] sm:items-center">
            <SearchField v-model="search" label="Favoriten durchsuchen" placeholder="Favoriten suchen …" />
            <USelect
              :model-value="sort"
              :items="favSortItems"
              value-key="value"
              label-key="label"
              class="w-full sm:w-auto sm:min-w-44"
              aria-label="Favoriten sortieren"
              @update:model-value="onSortChange"
            />
          </div>
          <div class="flex flex-wrap items-center gap-2">
            <UButton
              v-for="pill in favFilterPills"
              :key="pill.key"
              type="button"
              :color="kindFilter === pill.key ? 'primary' : 'neutral'"
              :variant="kindFilter === pill.key ? 'solid' : 'outline'"
              size="sm"
              class="h-7 rounded-full px-3 text-xs"
              @click="kindFilter = pill.key"
            >
              {{ pill.label }}
            </UButton>
            <UButton
              v-if="hasActiveFilters"
              type="button"
              color="neutral"
              variant="ghost"
              size="sm"
              trailing-icon="i-lucide-x"
              class="h-7 gap-1 rounded-full px-2.5 text-xs"
              @click="emit('resetFilters')"
            >
              Filter zurücksetzen
            </UButton>
          </div>
          <div
            v-if="filteredItems.length"
            class="flex flex-wrap items-center justify-between gap-2 rounded-xl border border-hairline/80 bg-surface-muted/40 px-3 py-2 text-xs"
          >
            <span class="font-medium tabular-nums">{{ selectedItems.length }} ausgewählt</span>
            <div class="flex flex-wrap items-center gap-2">
              <UButton
                color="neutral"
                variant="outline"
                size="sm"
                :disabled="bulkBusy"
                @click="emit('selectAll')"
              >
                Alle auswählen
              </UButton>
              <UButton
                color="neutral"
                variant="outline"
                size="sm"
                icon="i-lucide-download"
                :disabled="bulkBusy || !selectedItems.length"
                @click="emit('exportCsv', true)"
              >
                Auswahl CSV ({{ selectedItems.length }})
              </UButton>
              <UButton
                color="error"
                variant="solid"
                size="sm"
                icon="i-lucide-trash-2"
                :disabled="bulkBusy || !selectedItems.length"
                @click="emit('bulkRemove')"
              >
                Auswahl entfernen ({{ selectedItems.length }})
              </UButton>
              <UButton
                color="neutral"
                variant="ghost"
                size="sm"
                :disabled="bulkBusy || !selectedItems.length"
                @click="emit('clearSelection')"
              >
                Auswahl leeren
              </UButton>
            </div>
          </div>
        </template>

        <UEmpty
          v-if="!items.length"
          icon="i-lucide-star"
          title="Noch keine Favoriten gespeichert"
          description="Suche unten nach Unternehmen oder Themen und markiere sie mit einem Stern, um passende Aufträge in den Empfehlungen hervorzuheben."
        />
        <UEmpty
          v-else-if="!filteredItems.length"
          icon="i-lucide-star"
          title="Keine passenden Favoriten"
          description="Passe Suche oder Art-Filter an."
        />
        <ul v-else class="grid min-w-0 gap-2">
          <li v-for="item in filteredItems" :key="`${item.kind}:${item.id}`">
            <UCard
              :class="[portalCardClass({ accent: item.kind === 'topic' ? 'sky' : 'peach' }), 'rounded-2xl']"
              :ui="{
                body: 'flex flex-wrap items-center justify-between gap-3 px-4 py-3 sm:px-4 sm:py-3',
              }"
            >
              <div class="flex min-w-0 flex-1 flex-wrap items-center gap-2">
                <UCheckbox
                  :model-value="selectedKeys.has(`${item.kind}:${item.id}`)"
                  :disabled="bulkBusy || busyKey === `${item.kind}:${item.id}`"
                  :aria-label="`Favorit auswählen: ${item.label}`"
                  @update:model-value="emit('setSelection', `${item.kind}:${item.id}`, $event === true)"
                />
                <UIcon
                  v-if="item.kind === 'topic'"
                  name="i-lucide-tag"
                  class="size-4 shrink-0 text-info"
                  aria-hidden="true"
                />
                <UIcon
                  v-else
                  name="i-lucide-building-2"
                  class="size-4 shrink-0 text-warning"
                  aria-hidden="true"
                />
                <span class="min-w-0 text-sm font-medium wrap-anywhere">{{ item.label }}</span>
                <UBadge :color="item.kind === 'topic' ? 'info' : 'warning'" variant="subtle">
                  {{ item.kind === 'topic' ? 'Thema' : 'Unternehmen' }}
                </UBadge>
              </div>
              <UButton
                color="neutral"
                variant="outline"
                size="sm"
                icon="i-lucide-trash-2"
                class="shrink-0 rounded-full"
                :disabled="bulkBusy || busyKey === `${item.kind}:${item.id}`"
                @click="emit('removeFavourite', item.kind, item.id, item.label)"
              >
                Entfernen
              </UButton>
            </UCard>
          </li>
        </ul>
      </section>

      <slot name="pickers" />
    </template>
  </div>
</template>
