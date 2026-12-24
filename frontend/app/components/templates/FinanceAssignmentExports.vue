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
import Alert from '~/components/ui/Alert.vue'
import Input from '~/components/ui/Input.vue'
import Card from '~/components/ui/Card.vue'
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
  <Card accent="yellow" class="space-y-3 rounded-2xl p-4">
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
          >Abrechnung von<Input type="date" v-model="p_from" :disabled="busy"
        /></label>
        <label class="grid gap-1 text-sm font-medium"
          >Abrechnung bis<Input type="date" v-model="p_through" :disabled="busy"
        /></label>
        <FinanceExportMenu
          variant="default"
          label="Aufträge exportieren"
          :options="['csv', 'json']"
          :disabled="!period.success || busy || !data"
          @select="onAssignmentsExport"
        />
      </div>
      <Alert v-if="!period.success" tone="warning">Bitte höchstens 93 Tage wählen.</Alert>
    </template>
    <Alert v-if="status" tone="info">{{ status }}</Alert>
    <Alert v-if="error || (!data && state === 'denied')" tone="destructive">
      Export nicht verfügbar. Bitte Zugriff und Zeitraum prüfen.
    </Alert>
  </Card>
</template>
