<script setup lang="ts">
import ExportButton from '~/components/atoms/ExportButton.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import {
  qualificationHistoryActionLabels,
  type QualificationHistoryItem,
} from '~/composables/profile/useProfileQualificationHistory'
import { formatDateTimeDe } from '~/lib/format-cache'
import type { PortalSelectItem } from '~/lib/select-items'

defineProps<{
  open: boolean
  topicsLoading: boolean
  hasTopics: boolean
  topicId: string
  topicItems: PortalSelectItem[]
  items: QualificationHistoryItem[]
  loading: boolean
  hasMore: boolean
  error?: 'unavailable' | 'denied'
}>()

const emit = defineEmits<{
  close: []
  retryTopics: []
  retryEntries: []
  selectTopic: [value: unknown]
  loadMore: []
  exportCsv: []
  exportJson: []
}>()
</script>

<template>
  <UModal
    :open="open"
    title="Qualifikationsverlauf"
    description="Prüf- und Änderungsprotokoll je Thema."
    :ui="{ content: 'w-[min(42rem,calc(100%-2rem))] max-w-none' }"
    @update:open="!$event && emit('close')"
  >
    <template #body>
      <div class="grid gap-3 text-sm">
        <AsyncState v-if="topicsLoading" state="loading" />
        <AsyncState v-else-if="error && !hasTopics" :state="error" @retry="emit('retryTopics')" />
        <AsyncState v-else-if="!hasTopics" state="empty" message="Noch keine Qualifikationen hinterlegt." />
        <template v-else>
          <USelect
            :model-value="topicId || undefined"
            :items="topicItems"
            value-key="value"
            label-key="label"
            aria-label="Qualifikation auswählen"
            :disabled="loading"
            class="w-full"
            @update:model-value="emit('selectTopic', $event)"
          />
          <AsyncState v-if="loading && !items.length" state="loading" />
          <AsyncState v-else-if="error && !items.length" :state="error" @retry="emit('retryEntries')" />
          <AsyncState
            v-else-if="!items.length"
            state="empty"
            message="Noch keine Verlaufseinträge für dieses Thema."
          />
          <ul
            v-else
            class="divide-y divide-hairline/80 rounded-xl border border-hairline bg-surface-muted/30"
          >
            <li v-for="entry in items" :key="entry.id" class="grid gap-1.5 p-3">
              <div class="flex flex-wrap items-center justify-between gap-2">
                <div class="flex flex-wrap items-center gap-2">
                  <UBadge
                    :color="entry.verified ? 'success' : entry.verified === false ? 'warning' : 'neutral'"
                    :variant="entry.verified === null ? 'outline' : 'soft'"
                  >
                    {{ qualificationHistoryActionLabels[entry.action] ?? entry.action }}
                  </UBadge>
                  <span class="text-xs text-muted tabular-nums">v{{ entry.version }}</span>
                </div>
                <time class="text-xs text-muted tabular-nums" :datetime="entry.created_at">
                  {{ formatDateTimeDe(entry.created_at) }}
                </time>
              </div>
              <p v-if="entry.actor_name" class="text-xs text-muted wrap-anywhere">
                Durch: {{ entry.actor_name }}
              </p>
              <p v-if="entry.valid_until" class="text-xs text-muted tabular-nums">
                Gültig bis: {{ formatDateTimeDe(entry.valid_until) }}
              </p>
              <p v-if="entry.basis" class="text-xs wrap-anywhere">{{ entry.basis }}</p>
            </li>
          </ul>
          <UAlert
            v-if="error && items.length"
            role="alert"
            color="error"
            variant="subtle"
            title="Weitere Einträge konnten nicht geladen werden."
          />
          <UButton
            v-if="hasMore"
            type="button"
            color="neutral"
            variant="outline"
            size="sm"
            class="justify-self-start rounded-full"
            :disabled="loading"
            @click="emit('loadMore')"
          >
            {{ loading ? 'Wird geladen …' : 'Ältere Einträge laden' }}
          </UButton>
        </template>
      </div>
    </template>
    <template #footer>
      <div class="flex w-full flex-wrap justify-end gap-2">
        <UButton type="button" color="neutral" variant="outline" class="rounded-full" @click="emit('close')">
          Schließen
        </UButton>
        <ExportButton v-if="items.length" format="csv" @click="emit('exportCsv')">
          CSV exportieren
        </ExportButton>
        <ExportButton v-if="items.length" format="json" @click="emit('exportJson')">
          JSON exportieren
        </ExportButton>
      </div>
    </template>
  </UModal>
</template>
