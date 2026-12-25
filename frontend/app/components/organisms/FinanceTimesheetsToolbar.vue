<script setup lang="ts">
import FinanceExportMenu, { type FinanceExportOption } from '~/components/molecules/FinanceExportMenu.vue'
import type { TimesheetPeriodPreset } from '~/composables/finance/useFinanceTimesheets'
import { portalCardClass } from '~/lib/tones'

defineProps<{
  periodFrom: string
  periodUntil: string
  periodValid: boolean
  editableSessionCount: number
  filteredCount: number
  selectedCount: number
  canReview: boolean
  showAll: boolean
  loading: boolean
  busy: boolean
}>()

const emit = defineEmits<{
  'update:periodFrom': [value: string]
  'update:periodUntil': [value: string]
  newEntry: []
  exportSelect: [format: FinanceExportOption]
  preset: [preset: TimesheetPeriodPreset]
  refresh: []
  toggleAll: [checked: boolean]
}>()
</script>

<template>
  <UCard :class="[portalCardClass({ accent: 'blue' }), 'rounded-2xl']" :ui="{ body: 'space-y-3 p-4' }">
    <div class="flex flex-wrap items-center justify-between gap-2">
      <div class="flex items-center gap-2">
        <UIcon name="i-lucide-clock" class="size-5 text-tone" aria-hidden="true" />
        <h2 class="font-display text-lg font-semibold tracking-tight">Stundennachweise</h2>
      </div>
      <div class="flex flex-wrap gap-2 print:hidden">
        <UButton
          v-if="editableSessionCount"
          size="sm"
          color="primary"
          variant="solid"
          icon="i-lucide-plus"
          class="rounded-full"
          :disabled="busy || loading"
          @click="emit('newEntry')"
        >
          Stunden erfassen
        </UButton>
        <FinanceExportMenu
          :options="filteredCount ? ['csv', 'json', 'print'] : ['print']"
          :label="selectedCount ? `Exportieren (${selectedCount})` : 'Exportieren'"
          :disabled="busy"
          @select="emit('exportSelect', $event)"
        />
      </div>
    </div>

    <div class="flex flex-wrap gap-1.5" role="group" aria-label="Zeitraum-Schnellauswahl">
      <UButton
        type="button"
        size="sm"
        color="neutral"
        variant="outline"
        class="rounded-full"
        :disabled="loading || busy"
        @click="emit('preset', 'this_month')"
      >
        Diesen Monat
      </UButton>
      <UButton
        type="button"
        size="sm"
        color="neutral"
        variant="outline"
        class="rounded-full"
        :disabled="loading || busy"
        @click="emit('preset', 'last_month')"
      >
        Letzten Monat
      </UButton>
      <UButton
        type="button"
        size="sm"
        color="neutral"
        variant="outline"
        class="rounded-full"
        :disabled="loading || busy"
        @click="emit('preset', 'last_30')"
      >
        Letzte 30 Tage
      </UButton>
      <UButton
        type="button"
        size="sm"
        color="neutral"
        variant="outline"
        class="rounded-full"
        :disabled="loading || busy"
        @click="emit('preset', 'last_90')"
      >
        Letzte 90 Tage
      </UButton>
    </div>

    <form class="flex flex-wrap items-end gap-3 text-sm" @submit.prevent="emit('refresh')">
      <label class="grid min-w-36 gap-1 font-medium">
        Von
        <UInput
          :model-value="periodFrom"
          type="date"
          required
          :disabled="loading || busy"
          @update:model-value="emit('update:periodFrom', String($event ?? ''))"
        />
      </label>
      <label class="grid min-w-36 gap-1 font-medium">
        Bis (exklusiv)
        <UInput
          :model-value="periodUntil"
          type="date"
          required
          :disabled="loading || busy"
          @update:model-value="emit('update:periodUntil', String($event ?? ''))"
        />
      </label>
      <UButton
        type="submit"
        color="primary"
        variant="soft"
        class="rounded-full ring-1 ring-inset ring-primary/25"
        :disabled="!periodValid || loading || busy"
      >
        Aktualisieren
      </UButton>
      <UCheckbox
        v-if="canReview"
        :model-value="showAll"
        :disabled="loading || busy"
        label="Alle Dozenten"
        @update:model-value="emit('toggleAll', $event === true)"
      />
    </form>
    <UAlert
      v-if="!periodValid"
      color="warning"
      variant="soft"
      role="alert"
      title="Bitte einen gültigen Zeitraum von 1 bis 93 Tagen wählen."
    />
  </UCard>
</template>
