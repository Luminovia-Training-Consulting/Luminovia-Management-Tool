<script setup lang="ts">
import PortalToggleGroup, { type ToggleGroupChoice } from '~/components/atoms/PortalToggleGroup.vue'
import SearchField from '~/components/atoms/SearchField.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import type { RosterStatusFilter } from '~/composables/company/useCompanyRoster'
import type { CompanyLecturerBlock, Restrictions } from '~/lib/company-roster'

defineProps<{
  list: Restrictions | undefined
  visibleRows: readonly CompanyLecturerBlock[]
  memberIds: ReadonlySet<string>
  search: string
  statusFilter: RosterStatusFilter
  filterItems: readonly ToggleGroupChoice[]
  selectedIds: readonly string[]
  selected: CompanyLecturerBlock | undefined
  busy: boolean
  copiedKey: string
}>()

const emit = defineEmits<{
  'update:search': [value: string]
  'update:selected': [value: CompanyLecturerBlock | undefined]
  filterChange: [value: unknown]
  reload: []
  exportCsv: []
  exportJson: []
  selectAll: []
  clear: []
  bulkAction: [action: 'block' | 'unblock']
  toggleSelect: [lecturerId: string, checked: boolean]
  copyId: [key: string, id: string]
  confirmToggle: [row: CompanyLecturerBlock]
}>()
</script>

<template>
  <div class="grid min-w-0 gap-3 border-t border-hairline/80 pt-4">
    <div class="flex flex-wrap items-center justify-between gap-2">
      <h3 class="font-display font-semibold">Dozentensperren</h3>
      <div class="flex flex-wrap items-center gap-2">
        <UButton
          v-if="visibleRows.length"
          color="neutral"
          variant="outline"
          size="sm"
          icon="i-lucide-download"
          class="rounded-full"
          :disabled="busy"
          @click="emit('exportCsv')"
        >
          CSV exportieren
        </UButton>
        <UButton
          v-if="visibleRows.length"
          color="neutral"
          variant="outline"
          size="sm"
          icon="i-lucide-download"
          class="rounded-full"
          :disabled="busy"
          @click="emit('exportJson')"
        >
          JSON exportieren
        </UButton>
        <UButton
          color="neutral"
          variant="outline"
          size="sm"
          class="rounded-full"
          :disabled="busy"
          @click="emit('reload')"
          >{{ list ? 'Sperren aktualisieren' : 'Sperren laden' }}</UButton
        >
      </div>
    </div>
    <p class="text-muted">
      Sowohl durch das Unternehmen als auch durch die Verwaltung gesetzte Sperren werden hier angezeigt und
      können gesetzt oder aufgehoben werden. Eine Sperre entzieht den Zugriff auf Kurse dieses Unternehmens
      und verhindert neue Zuweisungen.
    </p>
    <template v-if="list">
      <form class="flex flex-wrap items-end gap-2" @submit.prevent="emit('reload')">
        <SearchField
          :model-value="search"
          class="w-full sm:min-w-48 sm:flex-1"
          label="Lehrkraft suchen"
          maxlength="120"
          :disabled="busy"
          @update:model-value="emit('update:search', String($event ?? ''))"
        />
        <UButton type="submit" color="neutral" variant="outline" class="rounded-full" :disabled="busy"
          >Suchen</UButton
        >
      </form>
      <div class="flex flex-wrap items-center gap-2">
        <PortalToggleGroup
          :model-value="statusFilter"
          :items="[...filterItems]"
          label="Lehrkräfte nach Status filtern"
          :disabled="busy"
          @update:model-value="emit('filterChange', $event)"
        />
      </div>
      <div
        v-if="list.can_write && visibleRows.length"
        class="flex flex-wrap items-center gap-2 rounded-xl border border-hairline/80 bg-surface-muted/35 px-3 py-2 text-xs"
        role="region"
        aria-label="Sammelaktionen für Dozentensperren"
      >
        <span class="font-medium tabular-nums">{{ selectedIds.length }} ausgewählt</span>
        <UButton
          size="sm"
          color="neutral"
          variant="outline"
          class="rounded-full"
          :disabled="busy || selectedIds.length === visibleRows.length"
          @click="emit('selectAll')"
        >
          Alle auswählen
        </UButton>
        <UButton
          v-if="selectedIds.length"
          size="sm"
          color="neutral"
          variant="ghost"
          class="rounded-full"
          :disabled="busy"
          @click="emit('clear')"
        >
          Auswahl aufheben
        </UButton>
        <template v-if="selectedIds.length">
          <UButton
            size="sm"
            color="neutral"
            variant="outline"
            class="rounded-full"
            :disabled="busy"
            @click="emit('bulkAction', 'unblock')"
          >
            Ausgewählte freigeben
          </UButton>
          <UButton
            size="sm"
            color="error"
            variant="solid"
            class="rounded-full"
            :disabled="busy"
            @click="emit('bulkAction', 'block')"
          >
            Ausgewählte sperren
          </UButton>
        </template>
      </div>
      <UAlert
        v-if="!list.can_write"
        color="info"
        variant="subtle"
        role="status"
        description="Sperren können derzeit nur eingesehen werden."
      />
      <AsyncState v-if="!list.rows.length" state="empty" message="Keine passenden Lehrkräfte." />
      <AsyncState
        v-else-if="!visibleRows.length"
        state="empty"
        message="Keine Lehrkräfte in dieser Filterauswahl."
      />
      <ul v-else class="divide-y divide-hairline/80">
        <li
          v-for="row in visibleRows"
          :key="row.lecturer_id"
          class="list-row-virtual grid gap-2 py-2.5 wrap-anywhere"
        >
          <div class="flex flex-wrap items-center justify-between gap-2">
            <div class="flex flex-wrap items-center gap-2">
              <UCheckbox
                v-if="list.can_write"
                :model-value="selectedIds.includes(row.lecturer_id)"
                :disabled="busy"
                :aria-label="row.display_name + ' auswählen'"
                @update:model-value="emit('toggleSelect', row.lecturer_id, $event === true)"
              />
              <strong>{{ row.display_name }}</strong>
              <UBadge :color="row.blocked ? 'error' : 'success'" variant="subtle">
                {{ row.blocked ? 'Gesperrt' : 'Freigegeben' }}
              </UBadge>
              <UBadge v-if="memberIds.has(row.lecturer_id)" color="info" variant="subtle">Im Pool</UBadge>
              <UButton
                type="button"
                size="sm"
                square
                color="neutral"
                variant="ghost"
                :icon="copiedKey === 'blk:' + row.lecturer_id ? 'i-lucide-check' : 'i-lucide-copy'"
                class="rounded-full"
                aria-label="Lehrkraft-ID kopieren"
                @click="emit('copyId', 'blk:' + row.lecturer_id, row.lecturer_id)"
              />
            </div>
            <UButton
              v-if="list.can_write && selected !== row"
              size="sm"
              color="neutral"
              variant="outline"
              class="rounded-full"
              :disabled="busy"
              @click="emit('update:selected', row)"
            >
              {{ row.blocked ? 'Freigeben' : 'Sperren' }}
            </UButton>
          </div>
          <div v-if="list.can_write && selected === row" class="grid gap-2">
            <p class="text-xs text-muted">
              {{
                row.blocked
                  ? 'Der Zugriff wird bei bestehender Berechtigung wiederhergestellt.'
                  : 'Die Sperre entzieht den Zugriff auf Kurse dieses Unternehmens und verhindert neue Zuweisungen. Buchungen und Abrechnungen bleiben erhalten.'
              }}
            </p>
            <div class="flex flex-wrap gap-2">
              <UButton size="sm" class="rounded-full" :disabled="busy" @click="emit('confirmToggle', row)">
                {{ row.blocked ? 'Freigabe' : 'Sperre' }} bestätigen
              </UButton>
              <UButton
                size="sm"
                color="neutral"
                variant="ghost"
                class="rounded-full"
                :disabled="busy"
                @click="emit('update:selected', undefined)"
              >
                Abbrechen
              </UButton>
            </div>
          </div>
        </li>
      </ul>
      <p v-if="list.more" class="text-xs text-muted">Bitte die Suche für weitere Treffer eingrenzen.</p>
    </template>
  </div>
</template>
