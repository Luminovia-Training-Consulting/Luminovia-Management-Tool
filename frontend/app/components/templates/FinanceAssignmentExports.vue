<script setup lang="ts">
import { ref, computed } from 'vue'
import { format, startOfMonth } from 'date-fns'
import { financeGuard } from '~/lib/finance-actions'
import { useScopedAction } from '~/composables/useScopedAction'
import { saveBlob } from '~/lib/document-download'
import { assignmentFile, assignmentPeriod, earningsFile } from '~/lib/finance-assignment'
import type { FinanceMode } from '~/lib/finance'
import ExportButton from '~/components/atoms/ExportButton.vue'
import FinanceExportMenu, { type FinanceExportOption } from '~/components/molecules/FinanceExportMenu.vue'
import { portalCardClass } from '~/lib/tones'
const props = defineProps<{ mode: FinanceMode }>()
const now = new Date(),
  p_from = ref(format(startOfMonth(now), 'yyyy-MM-dd')),
  p_through = ref(format(now, 'yyyy-MM-dd')),
  status = ref('')
const period = computed(() =>
  assignmentPeriod.safeParse({ p_from: p_from.value, p_through: p_through.value }),
)
const { data, state, error, run, busy } = useScopedAction(
  () => props.mode,
  async (_, ctx) => ctx,
)
function download(kind: 'csv' | 'json' | 'earnings') {
  const range = period.value,
    mode = props.mode
  status.value = ''
  void run(
    async (rpc, ctx) => {
      await financeGuard(ctx, mode)
      if (kind === 'earnings') return earningsFile(rpc, mode === 'staff')
      if (mode !== 'staff' || !range.success) throw new Error('denied')
      return assignmentFile(rpc, range.data, kind)
    },
    (file) => {
      if (!file) {
        status.value = 'Keine Daten für diese Auswahl.'
        return
      }
      saveBlob(file.blob, file.name)
      status.value = 'Download vorbereitet.'
    },
  )
}
function onAssignmentsExport(format: FinanceExportOption) {
  if (format === 'csv' || format === 'json') download(format)
}
</script>
<template>
  <UCard :class="[portalCardClass({ accent: 'yellow' }), 'rounded-2xl']" :ui="{ body: 'space-y-3 p-4' }">
    <header class="flex flex-wrap items-center justify-between gap-2">
      <h2 class="font-semibold">
        {{ mode === 'staff' ? 'Honorare und Auftragsabrechnung' : 'Meine Honorare' }}
      </h2>
      <ExportButton format="csv" :disabled="busy || !data" @click="download('earnings')"
        >Honorare als CSV</ExportButton
      >
    </header>
    <template v-if="mode === 'staff'">
      <div class="flex flex-wrap items-end gap-2 text-sm">
        <label class="grid gap-1 text-sm font-medium"
          >Abrechnung von<UInput v-model="p_from" type="date" :disabled="busy"
        /></label>
        <label class="grid gap-1 text-sm font-medium"
          >Abrechnung bis<UInput v-model="p_through" type="date" :disabled="busy"
        /></label>
        <FinanceExportMenu
          variant="default"
          label="Aufträge exportieren"
          :options="['csv', 'json']"
          :disabled="!period.success || busy || !data"
          @select="onAssignmentsExport"
        />
      </div>
      <UAlert
        v-if="!period.success"
        color="warning"
        variant="soft"
        role="status"
        title="Bitte höchstens 93 Tage wählen."
      />
    </template>
    <UAlert v-if="status" color="info" variant="soft" role="status" :title="status" />
    <UAlert
      v-if="error || (!data && state === 'denied')"
      color="error"
      variant="soft"
      role="alert"
      title="Export nicht verfügbar. Bitte Zugriff und Zeitraum prüfen."
    />
  </UCard>
</template>
