<script setup lang="ts">
import { ref, computed } from 'vue'
import { DateTime } from 'luxon'
import { financeGuard } from '~/lib/finance-actions'
import { useScopedAction } from '~/composables/useScopedAction'
import { saveBlob } from '~/lib/document-download'
import { assignmentFile, assignmentPeriod, earningsFile } from '~/lib/finance-assignment'
import type { FinanceMode } from '~/lib/finance'
import Input from '~/components/ui/Input.vue'
import Button from '~/components/ui/Button.vue'
import Card from '~/components/ui/Card.vue'
const props = defineProps<{ mode: FinanceMode }>()
const now = DateTime.local(),
  p_from = ref(now.startOf('month').toISODate()!),
  p_through = ref(now.toISODate()!),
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
</script>
<template>
  <Card class="space-y-3 p-4">
    <header class="flex flex-wrap items-center justify-between gap-2">
      <h2 class="font-semibold">
        {{ mode === 'staff' ? 'Honorare und Auftragsabrechnung' : 'Meine Honorare' }}
      </h2>
      <Button variant="outline" :disabled="busy || !data" @click="download('earnings')"
        >Honorare als CSV</Button
      >
    </header>
    <template v-if="mode === 'staff'">
      <div class="flex flex-wrap items-end gap-2 text-sm">
        <label>Abrechnung von<Input type="date" v-model="p_from" :disabled="busy" /></label>
        <label>Abrechnung bis<Input type="date" v-model="p_through" :disabled="busy" /></label>
        <Button :disabled="!period.success || busy || !data" @click="download('csv')"
          >Aufträge als CSV</Button
        >
        <Button variant="outline" :disabled="!period.success || busy || !data" @click="download('json')"
          >Aufträge als JSON</Button
        >
      </div>
      <p v-if="!period.success">Bitte höchstens 93 Tage wählen.</p>
    </template>
    <p v-if="status" role="status">{{ status }}</p>
    <p v-if="error || (!data && state === 'denied')" role="alert">
      Export nicht verfügbar. Bitte Zugriff und Zeitraum prüfen.
    </p>
  </Card>
</template>
