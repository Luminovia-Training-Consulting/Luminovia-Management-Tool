<script setup lang="ts">
import { FilePlus2, RefreshCw } from 'lucide-vue-next'
import Button from '~/components/ui/Button.vue'
import type { FinanceMode } from '~/lib/finance'

defineProps<{
  mode: FinanceMode
  modes: FinanceMode[]
  canSubmit: boolean
}>()
const emit = defineEmits<{
  submit: []
  switchMode: [mode: FinanceMode]
  refresh: []
}>()
</script>
<template>
  <header class="flex flex-wrap items-center justify-between gap-3">
    <h2 class="text-lg font-semibold">
      {{ mode === 'personal' ? 'Meine Rechnungen' : 'Alle Rechnungen' }}
    </h2>
    <div class="flex flex-wrap items-center gap-2">
      <Button v-if="canSubmit" @click="emit('submit')"
        ><FilePlus2 aria-hidden="true" />Rechnung einreichen</Button
      >
      <template v-if="modes.length > 1">
        <Button
          v-for="item in modes"
          :key="item"
          size="sm"
          :variant="item === mode ? 'default' : 'outline'"
          :aria-pressed="item === mode"
          @click="emit('switchMode', item)"
        >
          {{ item === 'personal' ? 'Eigene' : 'Verwaltung' }}
        </Button>
      </template>
      <Button size="icon" variant="ghost" aria-label="Rechnungen aktualisieren" @click="emit('refresh')"
        ><RefreshCw aria-hidden="true"
      /></Button>
    </div>
  </header>
</template>
