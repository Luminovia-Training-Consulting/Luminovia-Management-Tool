<script setup lang="ts">
import ExportButton from '~/components/atoms/ExportButton.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import {
  passportStatusLabels,
  type PassportStatusFilter,
  type QualificationPassport,
} from '~/composables/profile/useProfilePassport'
import { formatDateDe, formatDateTimeDe } from '~/lib/format-cache'

defineProps<{
  open: boolean
  loading: boolean
  error?: 'unavailable' | 'denied'
  passportData?: QualificationPassport
  fallbackName: string
  copiedHash: boolean
  filteredQualifications: QualificationPassport['data']['qualifications']
}>()

const statusFilter = defineModel<PassportStatusFilter>('statusFilter', { required: true })

const emit = defineEmits<{
  close: []
  retry: []
  copyHash: []
  exportCsv: []
  exportJson: []
}>()

const filterOptions: { value: PassportStatusFilter; label: string }[] = [
  { value: 'all', label: 'Alle' },
  { value: 'verified', label: 'Bestätigt' },
  { value: 'expired', label: 'Abgelaufen' },
  { value: 'unverified', label: 'Nicht bestätigt' },
]
</script>

<template>
  <UModal
    :open="open"
    title="Qualifikationspass"
    description="Signierter Stand deiner hinterlegten und bestätigten Qualifikationen."
    :ui="{ content: 'w-[min(46rem,calc(100%-2rem))] max-w-none' }"
    @update:open="!$event && emit('close')"
  >
    <template #body>
      <div class="grid gap-4 text-sm">
        <AsyncState v-if="loading" state="loading" />
        <AsyncState v-else-if="error" :state="error" @retry="emit('retry')" />
        <template v-else-if="passportData">
          <div class="grid gap-1.5 rounded-xl border border-hairline bg-surface-muted/35 p-3">
            <div class="flex flex-wrap items-center justify-between gap-2">
              <strong class="font-semibold wrap-anywhere">
                {{ passportData.data.display_name || fallbackName }}
              </strong>
              <time class="text-xs text-muted tabular-nums" :datetime="passportData.issued_at">
                Stand: {{ formatDateTimeDe(passportData.issued_at) }}
              </time>
            </div>
            <p class="flex flex-wrap items-center gap-1.5 text-xs text-muted break-all">
              <span>SHA-256: <code>{{ passportData.hash }}</code></span>
              <UButton
                type="button"
                color="neutral"
                variant="ghost"
                size="xs"
                square
                :icon="copiedHash ? 'i-lucide-check' : 'i-lucide-copy'"
                class="size-6 min-h-6 shrink-0 rounded-full p-0"
                aria-label="SHA-256-Prüfsumme kopieren"
                @click="emit('copyHash')"
              />
            </p>
            <p v-if="passportData.data.self_declared.languages.length" class="text-xs text-muted">
              Sprachen: {{ passportData.data.self_declared.languages.join(', ') }}
            </p>
          </div>
          <div
            v-if="passportData.data.qualifications.length"
            class="flex flex-wrap gap-1.5"
            role="group"
            aria-label="Qualifikationsstatus filtern"
          >
            <UButton
              v-for="opt in filterOptions"
              :key="opt.value"
              type="button"
              size="sm"
              class="rounded-full"
              :color="statusFilter === opt.value ? 'primary' : 'neutral'"
              :variant="statusFilter === opt.value ? 'solid' : 'outline'"
              :aria-pressed="statusFilter === opt.value"
              @click="statusFilter = opt.value"
            >
              {{ opt.label }}
            </UButton>
          </div>
          <AsyncState
            v-if="!passportData.data.qualifications.length"
            state="empty"
            message="Keine Qualifikationen im Pass enthalten."
          />
          <AsyncState
            v-else-if="!filteredQualifications.length"
            state="empty"
            message="Keine Qualifikationen entsprechen dem gewählten Status."
          />
          <ul v-else class="divide-y divide-hairline/80 rounded-xl border border-hairline">
            <li
              v-for="item in filteredQualifications"
              :key="item.topic_id"
              class="flex flex-wrap items-center justify-between gap-2 p-3"
            >
              <div class="min-w-0">
                <p class="font-medium wrap-anywhere">
                  {{ item.label_de || item.label_en || item.topic_id }}
                  {{ item.archived ? '(archiviert)' : '' }}
                </p>
                <p v-if="item.valid_until" class="text-xs text-muted tabular-nums">
                  Gültig bis {{ formatDateDe(item.valid_until) }}
                </p>
              </div>
              <UBadge
                :color="
                  item.status === 'verified' ? 'success' : item.status === 'expired' ? 'error' : 'warning'
                "
                variant="soft"
              >
                {{ passportStatusLabels[item.status] }}
              </UBadge>
            </li>
          </ul>
        </template>
      </div>
    </template>
    <template #footer>
      <div class="flex w-full flex-wrap justify-end gap-2">
        <UButton type="button" color="neutral" variant="outline" class="rounded-full" @click="emit('close')">
          Schließen
        </UButton>
        <ExportButton
          v-if="passportData"
          format="csv"
          :disabled="!filteredQualifications.length"
          @click="emit('exportCsv')"
        >
          CSV exportieren
        </ExportButton>
        <UButton
          v-if="passportData"
          type="button"
          color="primary"
          variant="solid"
          icon="i-lucide-download"
          class="rounded-full btn-brand-gradient text-white shadow-sm shadow-brand/25 hover:shadow-md hover:brightness-110"
          @click="emit('exportJson')"
        >
          JSON exportieren
        </UButton>
      </div>
    </template>
  </UModal>
</template>
