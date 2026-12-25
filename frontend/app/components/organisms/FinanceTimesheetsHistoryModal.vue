<script setup lang="ts">
import JsonPreview from '~/components/atoms/JsonPreview.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import { timesheetHistoryActionLabels } from '~/composables/finance/useFinanceTimesheets'
import { formatDateTimeDe } from '~/lib/format-cache'
import type { Timesheet, TimesheetHistoryEntry } from '~/lib/timesheets'

defineProps<{
  open: boolean
  target: Timesheet | undefined
  timeZone: string
  items: readonly TimesheetHistoryEntry[]
  loading: boolean
  error: 'denied' | 'unavailable' | undefined
}>()

const emit = defineEmits<{
  'update:open': [value: boolean]
  retry: []
}>()
</script>

<template>
  <UModal
    :open="open"
    title="Verlauf Stundennachweis"
    :description="target?.title"
    :ui="{
      content: 'max-h-[min(92dvh,56rem)] w-[min(52rem,calc(100%-2rem))] max-w-none',
      body: 'min-h-0 flex-1 overflow-y-auto',
    }"
    @update:open="emit('update:open', $event)"
  >
    <template #body>
      <AsyncState v-if="loading" state="loading" />
      <AsyncState v-else-if="error" :state="error" @retry="emit('retry')" />
      <AsyncState v-else-if="!items.length" state="empty" message="Keine Verlaufseinträge." />
      <ol v-else class="divide-y divide-hairline/80 text-sm">
        <li v-for="entry in items" :key="entry.id" class="list-row-virtual space-y-2 py-3 wrap-anywhere">
          <div class="flex flex-wrap items-center justify-between gap-2">
            <strong>{{ timesheetHistoryActionLabels[entry.action] ?? entry.action }}</strong>
            <span class="text-xs text-muted tabular-nums">
              {{ formatDateTimeDe(entry.created_at, target?.time_zone ?? timeZone) }}
            </span>
          </div>
          <JsonPreview v-if="entry.before_state" label="Vorher" :value="entry.before_state" />
          <JsonPreview label="Nachher" :value="entry.after_state" />
        </li>
      </ol>
    </template>
  </UModal>
</template>
