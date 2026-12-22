<script setup lang="ts">
import { FilePlus2, RefreshCw, ShieldCheck, UserRound } from 'lucide-vue-next'
import Button from '~/components/ui/Button.vue'
import PageHeader from '~/components/atoms/PageHeader.vue'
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
  <PageHeader
    :level="2"
    accent="yellow"
    :eyebrow="mode === 'personal' ? 'Meine Finanzen' : 'Plattformfinanzen'"
    :title="mode === 'personal' ? 'Meine Rechnungen' : 'Alle Rechnungen'"
  >
    <template #actions>
      <div
        v-if="modes.length > 1"
        class="flex flex-wrap gap-1 rounded-full border border-hairline/80 bg-surface-muted/60 p-1"
      >
        <Button
          v-for="item in modes"
          :key="item"
          size="sm"
          shape="pill"
          :variant="item === mode ? 'tinted' : 'ghost'"
          :aria-pressed="item === mode"
          @click="emit('switchMode', item)"
        >
          <UserRound v-if="item === 'personal'" aria-hidden="true" /><ShieldCheck v-else aria-hidden="true" />
          {{ item === 'personal' ? 'Eigene' : 'Verwaltung' }}
        </Button>
      </div>
      <Button v-if="canSubmit" shape="pill" @click="emit('submit')"
        ><FilePlus2 aria-hidden="true" />Rechnung einreichen</Button
      >
      <Button
        size="icon"
        shape="pill"
        variant="tinted"
        aria-label="Rechnungen aktualisieren"
        @click="emit('refresh')"
        ><RefreshCw aria-hidden="true"
      /></Button>
    </template>
  </PageHeader>
</template>
