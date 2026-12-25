<script setup lang="ts">
import ExportButton from '~/components/atoms/ExportButton.vue'
import InfiniteSentinel from '~/components/atoms/InfiniteSentinel.vue'
import PortalToggleGroup, { type ToggleGroupChoice } from '~/components/atoms/PortalToggleGroup.vue'
import SearchField from '~/components/atoms/SearchField.vue'
import { DELETION_STATUS_LABELS, type DeletionLogStatus } from '~/composables/admin/useAdminDeletions'
import { kindNames, type Receipt } from '~/lib/admin-deletions'
import { isDeletableKind } from '~/lib/entity-removal'
import { fromSelectValue, toSelectValue } from '~/lib/select-items'
import { portalCardClass } from '~/lib/tones'

const logSearch = defineModel<string>('logSearch', { required: true })
const logKind = defineModel<string>('logKind', { required: true })
const limit = defineModel<number>('limit', { required: true })

defineProps<{
  totalCount: number
  filteredCount: number
  log: readonly Receipt[]
  logKindItems: { label: string; value: string }[]
  logStatus: DeletionLogStatus
  logStatusItems: ToggleGroupChoice[]
  resumingId: string
  refreshBusy: boolean
  copiedKey: string
}>()

const emit = defineEmits<{
  exportCsv: []
  exportJson: []
  refresh: []
  statusChange: [value: unknown]
  resume: [row: Receipt]
  copy: [key: string, value: string]
}>()
</script>

<template>
  <UCard :class="portalCardClass({ accent: 'pink' })" :ui="{ body: 'grid min-w-0 gap-3 p-4' }">
    <div class="flex flex-wrap items-center justify-between gap-2">
      <h3 class="font-display text-lg font-semibold tabular-nums">
        Vorgänge ({{ filteredCount }}
        <template v-if="filteredCount !== totalCount"> / {{ totalCount }}</template>)
      </h3>
      <div class="flex flex-wrap gap-2">
        <ExportButton format="csv" :disabled="!filteredCount" @click="emit('exportCsv')">
          CSV exportieren
        </ExportButton>
        <ExportButton format="json" :disabled="!filteredCount" @click="emit('exportJson')">
          JSON exportieren
        </ExportButton>
        <UButton
          type="button"
          color="neutral"
          variant="outline"
          class="rounded-full"
          :disabled="refreshBusy"
          @click="emit('refresh')"
        >
          Aktualisieren
        </UButton>
      </div>
    </div>
    <div v-if="totalCount" class="flex flex-wrap items-center gap-2">
      <SearchField
        v-model="logSearch"
        class="w-full sm:min-w-52 sm:flex-1"
        label="Vorgänge durchsuchen"
        placeholder="Vorgangs-ID, Datensatz-ID oder Typ"
      />
      <USelect
        :model-value="toSelectValue(logKind)"
        :items="logKindItems"
        value-key="value"
        label-key="label"
        class="w-full sm:w-48"
        aria-label="Vorgangs-Datensatztyp filtern"
        @update:model-value="logKind = fromSelectValue($event)"
      />
      <PortalToggleGroup
        :model-value="logStatus"
        :items="logStatusItems"
        label="Vorgangsstatus filtern"
        @update:model-value="emit('statusChange', $event)"
      />
    </div>
    <p v-if="!log.length" class="text-sm text-muted">Keine Vorgänge gemeldet.</p>
    <ul v-else class="divide-y divide-hairline/80">
      <li
        v-for="row in log"
        :key="row.operation_id"
        class="list-row-virtual grid min-w-0 gap-1 py-3 text-sm wrap-anywhere"
      >
        <div class="flex flex-wrap items-center justify-between gap-2">
          <strong>{{ kindNames[row.kind] ?? row.kind }} · {{ DELETION_STATUS_LABELS[row.status] }}</strong>
          <UButton
            v-if="row.status !== 'completed' && isDeletableKind(row.kind)"
            type="button"
            color="neutral"
            variant="outline"
            size="sm"
            class="rounded-full"
            :disabled="Boolean(resumingId) || refreshBusy"
            @click="emit('resume', row)"
          >
            {{ resumingId === row.operation_id ? 'Wird fortgesetzt …' : 'Fortsetzen' }}
          </UButton>
        </div>
        <div class="flex flex-wrap items-center gap-1.5 text-muted tabular-nums">
          <span>Vorgang {{ row.operation_id }}</span>
          <UButton
            type="button"
            size="sm"
            square
            color="neutral"
            variant="ghost"
            class="size-9 min-h-0 rounded-full"
            :icon="copiedKey === 'op:' + row.operation_id ? 'i-lucide-check' : 'i-lucide-copy'"
            aria-label="Vorgangs-ID kopieren"
            @click="emit('copy', 'op:' + row.operation_id, row.operation_id)"
          />
        </div>
        <div class="flex flex-wrap items-center gap-1.5 text-muted tabular-nums">
          <span>Datensatz {{ row.id }}</span>
          <UButton
            type="button"
            size="sm"
            square
            color="neutral"
            variant="ghost"
            class="size-9 min-h-0 rounded-full"
            :icon="copiedKey === 'rec:' + row.operation_id ? 'i-lucide-check' : 'i-lucide-copy'"
            aria-label="Datensatz-ID kopieren"
            @click="emit('copy', 'rec:' + row.operation_id, row.id)"
          />
        </div>
      </li>
    </ul>
    <template v-if="limit < filteredCount">
      <p class="text-xs text-muted tabular-nums">
        {{ log.length }} von {{ filteredCount }} Vorgängen angezeigt
      </p>
      <InfiniteSentinel :key="limit" @visible="limit += 25" />
    </template>
  </UCard>
</template>
