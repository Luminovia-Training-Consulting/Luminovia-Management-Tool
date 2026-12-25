<script setup lang="ts">
import { defineAsyncComponent } from 'vue'
import {
  formatSystemCount,
  storageTableColumns,
  storageTableUi,
  type StorageKindRow,
  type StorageSortKey,
} from '~/composables/admin/useAdminPlatformSystem'
import { formatBytes, type PlatformSystemOverview } from '~/lib/platform-system'
import { portalCardClass } from '~/lib/tones'

const FinanceBarChart = defineAsyncComponent(() => import('~/components/atoms/FinanceBarChart.vue'))
const FinanceDonut = defineAsyncComponent(() => import('~/components/atoms/FinanceDonut.vue'))

defineProps<{
  storage: PlatformSystemOverview['storage']
  donutEntries: { label: string; value: number }[]
  statusLabels: string[]
  statusSeries: { key: string; label: string; values: number[] }[]
  kindRows: StorageKindRow[]
  storageSortKey: StorageSortKey
  storageSortDir: 'asc' | 'desc'
  storageSorting: { id: string; desc: boolean }[]
}>()

const emit = defineEmits<{
  toggleSort: [key: StorageSortKey]
  exportCsv: []
}>()
</script>

<template>
  <section aria-label="Speicherverteilung" class="grid min-w-0 gap-4 lg:grid-cols-2">
    <UCard :class="portalCardClass({ accent: 'blue' })" :ui="{ body: 'grid min-w-0 gap-4' }">
      <header class="flex items-center gap-2.5">
        <UIcon name="i-lucide-hard-drive" class="size-5 shrink-0 text-tone" aria-hidden="true" />
        <div class="min-w-0">
          <h3 class="font-display text-lg font-semibold tracking-tight">Speicher nach Dokumenttyp</h3>
          <p class="text-sm text-muted">Aktuelles Datenvolumen in Bytes je Kategorie.</p>
        </div>
      </header>
      <p v-if="!donutEntries.length" class="text-sm text-muted">Keine Dokumente vorhanden.</p>
      <FinanceDonut
        v-else
        label="Speichervolumen nach Dokumenttyp"
        :entries="donutEntries"
        :format="formatBytes"
      />
    </UCard>

    <UCard :class="portalCardClass({ accent: 'mint' })" :ui="{ body: 'grid min-w-0 gap-4' }">
      <header class="space-y-0.5">
        <h3 class="font-display text-lg font-semibold tracking-tight">Dokumente nach Prüfstatus</h3>
        <p class="text-sm text-muted">
          {{ formatSystemCount(storage.clean_documents) }} geprüft ·
          {{ formatSystemCount(storage.pending_documents) }} in Quarantäne oder Prüfung
        </p>
      </header>
      <p v-if="!statusLabels.length" class="text-sm text-muted">Keine Statusdaten vorhanden.</p>
      <FinanceBarChart
        v-else
        label="Dokumentanzahl nach Prüfstatus"
        :labels="statusLabels"
        :series="statusSeries"
        :format="formatSystemCount"
      />
    </UCard>
  </section>

  <UCard :class="portalCardClass({ accent: 'blue' })" :ui="{ body: 'grid min-w-0 gap-4' }">
    <header class="flex flex-wrap items-baseline justify-between gap-2">
      <div class="space-y-0.5">
        <h3 class="font-display text-lg font-semibold tracking-tight">Speicheraufschlüsselung</h3>
        <p class="text-sm text-muted">
          Aggregierte Dokumenttypen inklusive Dateigröße und Anteil am Gesamtvolumen.
        </p>
      </div>
      <div class="flex flex-wrap items-center gap-2">
        <UBadge color="neutral" variant="outline" class="tabular-nums">
          Versionen: {{ formatSystemCount(storage.version_count) }} ·
          {{ formatBytes(storage.version_bytes) }}
        </UBadge>
        <UButton
          v-if="kindRows.length"
          type="button"
          color="neutral"
          variant="outline"
          size="sm"
          icon="i-lucide-download"
          class="rounded-full"
          @click="emit('exportCsv')"
        >
          CSV exportieren
        </UButton>
      </div>
    </header>
    <UTable
      :data="kindRows"
      :columns="storageTableColumns"
      :sorting="storageSorting"
      :manual-sorting="true"
      caption="Speicheraufschlüsselung nach Dokumenttyp"
      :get-row-id="(row) => row.kind"
      :ui="storageTableUi"
    >
      <template #label-header>
        <UButton
          type="button"
          size="sm"
          color="neutral"
          variant="ghost"
          class="min-h-11 lg:min-h-8 px-2"
          @click="emit('toggleSort', 'label')"
        >
          Dokumenttyp{{ storageSortKey === 'label' ? (storageSortDir === 'asc' ? ' ↑' : ' ↓') : '' }}
        </UButton>
      </template>
      <template #document_count-header>
        <UButton
          type="button"
          size="sm"
          color="neutral"
          variant="ghost"
          class="min-h-11 lg:min-h-8 px-2"
          @click="emit('toggleSort', 'document_count')"
        >
          Anzahl{{ storageSortKey === 'document_count' ? (storageSortDir === 'asc' ? ' ↑' : ' ↓') : '' }}
        </UButton>
      </template>
      <template #total_bytes-header>
        <UButton
          type="button"
          size="sm"
          color="neutral"
          variant="ghost"
          class="min-h-11 lg:min-h-8 px-2"
          @click="emit('toggleSort', 'total_bytes')"
        >
          Volumen{{ storageSortKey === 'total_bytes' ? (storageSortDir === 'asc' ? ' ↑' : ' ↓') : '' }}
        </UButton>
      </template>
      <template #share-header>
        <UButton
          type="button"
          size="sm"
          color="neutral"
          variant="ghost"
          class="min-h-11 lg:min-h-8 px-2"
          @click="emit('toggleSort', 'share')"
        >
          Anteil{{ storageSortKey === 'share' ? (storageSortDir === 'asc' ? ' ↑' : ' ↓') : '' }}
        </UButton>
      </template>
      <template #document_count-cell="{ row }">
        {{ formatSystemCount(row.original.document_count) }}
      </template>
      <template #total_bytes-cell="{ row }">
        {{ formatBytes(row.original.total_bytes) }}
      </template>
      <template #share-cell="{ row }">
        {{ row.original.share.toLocaleString('de-DE', { maximumFractionDigits: 1 }) }} %
      </template>
      <template #empty>Noch keine Dateien im Speicher erfasst.</template>
    </UTable>
  </UCard>
</template>
