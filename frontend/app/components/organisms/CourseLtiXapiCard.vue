<script setup lang="ts">
import ExportButton from '~/components/atoms/ExportButton.vue'
import JsonPreview from '~/components/atoms/JsonPreview.vue'
import KeyValue from '~/components/atoms/KeyValue.vue'
import SearchField from '~/components/atoms/SearchField.vue'
import { LTI_XAPI_PRESETS } from '~/composables/courses/useCourseLtiToolSettings'
import { formatDateTimeDe } from '~/lib/format-cache'
import type { XapiDeliveryMonitor, XapiStatementsResult } from '~/lib/lti'
import { portalCardClass } from '~/lib/tones'

const xapiFrom = defineModel<string>('from', { required: true })
const xapiUntil = defineModel<string>('until', { required: true })
const xapiFilter = defineModel<string>('filter', { required: true })

defineProps<{
  xapiMonitor: XapiDeliveryMonitor | null | undefined
  xapiMonitorLoading: boolean
  xapiStatements: XapiStatementsResult | undefined
  xapiStatementsLoading: boolean
  xapiError: string
  filteredXapiCount: number
  filteredXapiPreview: XapiStatementsResult | undefined
}>()

const emit = defineEmits<{
  loadMonitor: []
  applyPreset: [hours: number]
  submitWindow: []
  exportCsv: []
  exportJson: []
}>()
</script>

<template>
  <UCard :class="portalCardClass({ accent: 'lilac' })" :ui="{ body: 'grid gap-3 p-4 text-sm' }">
    <div class="flex flex-wrap items-center justify-between gap-2">
      <h3 class="font-display font-semibold">xAPI-Überwachung &amp; Statements</h3>
      <UButton
        type="button"
        size="sm"
        color="neutral"
        variant="outline"
        class="rounded-full"
        :disabled="xapiMonitorLoading"
        @click="emit('loadMonitor')"
      >
        {{ xapiMonitorLoading ? 'Lädt …' : 'Zustellstatus laden' }}
      </UButton>
    </div>
    <p v-if="xapiMonitor === null" class="text-xs text-muted">
      Noch kein xAPI-Zustellstatus für diesen Kurs gemeldet.
    </p>
    <dl v-else-if="xapiMonitor" class="grid gap-2 sm:grid-cols-2 lg:grid-cols-4">
      <KeyValue label="Übermittelt" :value="String(xapiMonitor.submitted)" />
      <KeyValue label="Wiederholungen" :value="String(xapiMonitor.retries)" />
      <KeyValue
        label="Gemeldet am"
        :value="xapiMonitor.reported_at ? formatDateTimeDe(xapiMonitor.reported_at) : '—'"
      />
      <KeyValue label="Fehler" :value="xapiMonitor.failure || 'Keiner'" />
    </dl>

    <div class="flex flex-wrap items-center gap-1.5 border-t border-hairline pt-3">
      <span class="text-xs text-muted">Zeitraum:</span>
      <UButton
        v-for="preset in LTI_XAPI_PRESETS"
        :key="preset.label"
        type="button"
        size="sm"
        color="neutral"
        variant="outline"
        class="h-7 min-h-7 rounded-full px-2.5 text-xs"
        @click="emit('applyPreset', preset.hours)"
      >
        {{ preset.label }}
      </UButton>
    </div>
    <form class="grid gap-2 sm:grid-cols-3 sm:items-end" @submit.prevent="emit('submitWindow')">
      <div class="grid gap-1">
        <label for="xapi-from" class="text-sm font-medium leading-none">Von (lokale Zeit)</label>
        <UInput id="xapi-from" v-model="xapiFrom" type="datetime-local" required class="w-full" />
      </div>
      <div class="grid gap-1">
        <label for="xapi-until" class="text-sm font-medium leading-none">Bis (lokale Zeit)</label>
        <UInput id="xapi-until" v-model="xapiUntil" type="datetime-local" required class="w-full" />
      </div>
      <UButton
        type="submit"
        size="sm"
        color="neutral"
        variant="outline"
        class="rounded-full"
        :disabled="xapiStatementsLoading"
      >
        {{ xapiStatementsLoading ? 'Lädt …' : 'Statements laden' }}
      </UButton>
    </form>
    <UAlert v-if="xapiError" color="error" variant="subtle" role="alert" :description="xapiError" />
    <template v-if="xapiStatements && filteredXapiPreview">
      <div class="grid gap-2 sm:grid-cols-[minmax(0,1fr)_auto] sm:items-center">
        <SearchField
          v-model="xapiFilter"
          label="xAPI-Statements filtern"
          placeholder="Akteur, Verb, Objekt oder ID"
        />
        <div class="flex flex-wrap gap-2">
          <ExportButton format="csv" :disabled="!filteredXapiCount" @click="emit('exportCsv')">
            CSV
          </ExportButton>
          <ExportButton format="json" :disabled="!filteredXapiCount" @click="emit('exportJson')">
            JSON
          </ExportButton>
        </div>
      </div>
      <JsonPreview
        :label="`xAPI ${filteredXapiPreview.xapi_version} (${filteredXapiPreview.statements.length} von ${xapiStatements.statements.length} Statements)`"
        :value="filteredXapiPreview"
      />
    </template>
  </UCard>
</template>
