<script setup lang="ts">
import ExportButton from '~/components/atoms/ExportButton.vue'
import InfiniteSentinel from '~/components/atoms/InfiniteSentinel.vue'
import SearchField from '~/components/atoms/SearchField.vue'
import type { DeletionTarget } from '~/composables/admin/useAdminDeletions'
import type { ResourcePage } from '~/lib/admin-deletions'
import { isDeletableKind, type DeletableKind } from '~/lib/entity-removal'
import { fromSelectValue, toSelectValue } from '~/lib/select-items'
import { portalCardClass } from '~/lib/tones'

const kind = defineModel<string>('kind', { required: true })
const query = defineModel<string>('query', { required: true })
const shiftPressed = defineModel<boolean>('shiftPressed', { required: true })

defineProps<{
  searchKindItems: { label: string; value: string }[]
  searchBusy: boolean
  hasSearched: boolean
  searchItems: ResourcePage['items']
  searchPageCount: number
  deletableCount: number
  selectedIds: readonly string[]
  selectedSet: ReadonlySet<string>
  selectedTargetsCount: number
  queueLength: number
  queueIndex: number
  searchError: boolean
  autoLoadPaused: boolean
  nextCursor: string | null
  copiedKey: string
}>()

const emit = defineEmits<{
  search: [cursor?: string]
  exportCsv: []
  exportJson: []
  previousPage: []
  resetFirst: []
  selectAll: []
  clearSelection: []
  startQueue: []
  skipQueueItem: []
  stopQueue: []
  toggleSelection: [id: string, checked: boolean]
  copy: [key: string, value: string]
  removeSingle: [target: DeletionTarget]
  resumeAutoLoad: []
}>()
</script>

<template>
  <UCard :class="portalCardClass({ accent: 'lilac' })" :ui="{ body: 'grid min-w-0 gap-3 p-4' }">
    <h3 class="font-display text-lg font-semibold">Datensätze prüfen</h3>
    <form class="grid gap-3 md:grid-cols-[1fr_1fr_auto]" @submit.prevent="emit('search')">
      <USelect
        :model-value="toSelectValue(kind)"
        :items="searchKindItems"
        value-key="value"
        label-key="label"
        class="w-full"
        aria-label="Datensatztyp"
        required
        :disabled="searchBusy"
        @update:model-value="kind = fromSelectValue($event)"
      />
      <SearchField
        v-model="query"
        label="Datensätze durchsuchen"
        placeholder="Suchbegriff"
        maxlength="120"
        :disabled="searchBusy"
      />
      <UButton
        type="submit"
        color="neutral"
        variant="outline"
        class="rounded-full"
        :disabled="searchBusy || !kind"
      >
        Suchen
      </UButton>
    </form>
    <p v-if="searchBusy && !hasSearched" class="text-sm text-muted">Suche läuft…</p>
    <template v-if="hasSearched">
      <div class="flex flex-wrap items-center justify-between gap-2 text-xs text-muted tabular-nums">
        <span>
          {{ searchItems.length }} Treffer geladen
          <template v-if="searchPageCount > 1"> · Abschnitt {{ searchPageCount }}</template>
        </span>
        <div class="flex flex-wrap items-center gap-2">
          <ExportButton
            v-if="searchItems.length"
            format="csv"
            :disabled="searchBusy"
            @click="emit('exportCsv')"
          >
            CSV exportieren{{ selectedIds.length ? ` (${selectedIds.length})` : '' }}
          </ExportButton>
          <ExportButton
            v-if="searchItems.length"
            format="json"
            :disabled="searchBusy"
            @click="emit('exportJson')"
          >
            JSON exportieren{{ selectedIds.length ? ` (${selectedIds.length})` : '' }}
          </ExportButton>
          <template v-if="searchPageCount > 1">
            <UButton
              type="button"
              color="neutral"
              variant="outline"
              size="sm"
              class="rounded-full"
              :disabled="searchBusy"
              @click="emit('previousPage')"
            >
              Vorherige Seite
            </UButton>
            <UButton
              v-if="searchPageCount > 2"
              type="button"
              color="neutral"
              variant="ghost"
              size="sm"
              class="rounded-full"
              :disabled="searchBusy"
              @click="emit('resetFirst')"
            >
              Zum Anfang
            </UButton>
          </template>
        </div>
      </div>
      <div
        v-if="deletableCount"
        class="flex flex-wrap items-center gap-2 rounded-xl border border-hairline/80 bg-surface-muted/40 p-3 text-sm"
      >
        <UBadge color="neutral" variant="outline" class="tabular-nums">
          {{ selectedTargetsCount }} ausgewählt
        </UBadge>
        <UButton
          type="button"
          color="neutral"
          variant="outline"
          size="sm"
          class="rounded-full"
          :disabled="searchBusy"
          @click="emit('selectAll')"
        >
          Alle auswählbaren auswählen ({{ deletableCount }})
        </UButton>
        <UButton
          v-if="selectedTargetsCount"
          type="button"
          color="neutral"
          variant="ghost"
          size="sm"
          class="rounded-full"
          @click="emit('clearSelection')"
        >
          Auswahl aufheben
        </UButton>
        <UButton
          v-if="selectedTargetsCount"
          type="button"
          color="error"
          variant="solid"
          size="sm"
          class="rounded-full"
          @click="emit('startQueue')"
        >
          Auswahl schrittweise löschen ({{ selectedTargetsCount }})
        </UButton>
      </div>
      <UAlert v-if="queueLength" color="info" variant="subtle" role="status">
        <template #description>
          <div class="flex flex-wrap items-center justify-between gap-2">
            <span class="tabular-nums">
              Warteschlange: Eintrag {{ queueIndex + 1 }} von {{ queueLength }}
            </span>
            <div class="flex flex-wrap gap-2">
              <UButton
                type="button"
                color="neutral"
                variant="outline"
                size="sm"
                class="rounded-full"
                @click="emit('skipQueueItem')"
              >
                Überspringen
              </UButton>
              <UButton
                type="button"
                color="neutral"
                variant="ghost"
                size="sm"
                class="rounded-full"
                @click="emit('stopQueue')"
              >
                Warteschlange beenden
              </UButton>
            </div>
          </div>
        </template>
      </UAlert>
      <p v-if="!searchItems.length" class="text-sm text-muted">Keine Treffer.</p>
      <ul v-else class="divide-y divide-hairline/80">
        <li
          v-for="item in searchItems"
          :key="item.id"
          class="list-row-virtual flex min-w-0 flex-wrap items-start gap-3 py-2 text-sm wrap-anywhere"
        >
          <div
            v-if="item.can_delete && isDeletableKind(item.kind)"
            class="shrink-0"
            @pointerdown.capture="shiftPressed = $event.shiftKey"
          >
            <UCheckbox
              :model-value="selectedSet.has(item.id)"
              :aria-label="item.label + ' für Warteschlange auswählen'"
              @update:model-value="emit('toggleSelection', item.id, $event === true)"
            />
          </div>
          <div class="grid min-w-0 flex-1 gap-1">
            <strong>{{ item.label }}</strong>
            <div class="flex flex-wrap items-center gap-1.5 text-muted tabular-nums">
              <span>{{ item.owner_label }} {{ item.id }}</span>
              <UButton
                type="button"
                size="sm"
                square
                color="neutral"
                variant="ghost"
                class="size-9 min-h-0 rounded-full"
                :icon="copiedKey === 'item:' + item.id ? 'i-lucide-check' : 'i-lucide-copy'"
                aria-label="Datensatz-ID kopieren"
                @click="emit('copy', 'item:' + item.id, item.id)"
              />
            </div>
            <UButton
              v-if="item.can_delete && isDeletableKind(item.kind)"
              type="button"
              color="neutral"
              variant="outline"
              size="sm"
              class="justify-self-start rounded-full text-danger"
              @click="
                emit('removeSingle', {
                  id: item.id,
                  kind: item.kind as DeletableKind,
                  label: item.label,
                })
              "
            >
              Endgültig löschen
            </UButton>
          </div>
        </li>
      </ul>
      <UAlert v-if="searchError" color="error" variant="subtle" role="alert">
        <template #description>
          <div class="flex flex-wrap items-center justify-between gap-2">
            <span>Weitere Treffer konnten nicht geladen werden.</span>
            <UButton
              v-if="nextCursor"
              type="button"
              size="sm"
              color="neutral"
              variant="outline"
              class="rounded-full"
              :disabled="searchBusy"
              @click="emit('search', nextCursor)"
            >
              Erneut versuchen
            </UButton>
          </div>
        </template>
      </UAlert>
      <p v-else-if="searchBusy" class="text-xs text-muted">Weitere Datensätze werden geladen…</p>
      <UButton
        v-else-if="autoLoadPaused && nextCursor"
        type="button"
        color="neutral"
        variant="outline"
        size="sm"
        class="justify-self-start rounded-full"
        @click="emit('resumeAutoLoad')"
      >
        Weiter laden
      </UButton>
      <InfiniteSentinel v-else-if="nextCursor" :key="nextCursor" @visible="emit('search', nextCursor)" />
    </template>
  </UCard>
</template>
