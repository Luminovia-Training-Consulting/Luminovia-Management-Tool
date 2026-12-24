<script setup lang="ts">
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
        <UButton
          v-for="item in modes"
          :key="item"
          size="sm"
          :color="item === mode ? 'primary' : 'neutral'"
          :variant="item === mode ? 'soft' : 'ghost'"
          :icon="item === 'personal' ? 'i-lucide-user-round' : 'i-lucide-shield-check'"
          class="rounded-full"
          :aria-pressed="item === mode"
          @click="emit('switchMode', item)"
        >
          {{ item === 'personal' ? 'Eigene' : 'Verwaltung' }}
        </UButton>
      </div>
      <UButton
        v-if="canSubmit"
        color="primary"
        variant="solid"
        icon="i-lucide-file-plus-2"
        class="rounded-full"
        @click="emit('submit')"
        >Rechnung einreichen</UButton
      >
      <UButton
        size="sm"
        square
        color="primary"
        variant="soft"
        icon="i-lucide-refresh-cw"
        class="size-11 rounded-full"
        aria-label="Rechnungen aktualisieren"
        @click="emit('refresh')"
      />
    </template>
  </PageHeader>
</template>
