<script setup lang="ts">
import CourseAttachmentPicker from '~/components/molecules/CourseAttachmentPicker.vue'
import type { CourseAttachment } from '~/lib/course-attachment'
import type { CourseReadiness } from '~/lib/course-readiness'
import { invoiceDate } from '~/lib/finance'
import { portalCardClass } from '~/lib/tones'

const props = defineProps<{
  course: CourseReadiness
  actor?: string
  busy: boolean
  dayBulkBusy: boolean
  dayBulkNotice: string
  dayBulkError: string
  hasWarning: boolean
  transferError: string
  unpreparedDaysCount: number
  pendingDays: ReadonlySet<string>
  pendingAccess: ReadonlySet<string>
  optimisticDays: ReadonlyMap<string, boolean>
  optimisticAccess: ReadonlyMap<string, boolean>
}>()

const emit = defineEmits<{
  markAllDaysPrepared: []
  toggleAccess: [lecturerId: string, prepared: boolean]
  toggleDay: [day: string, lecturerId: string, prepared: boolean]
  outline: [lecturerId: string]
  upload: [entry: CourseAttachment]
}>()

const dayKey = (lecturerId: string, day: string) => `${lecturerId}:${day}`

function isAccessPrepared(access: { id: string; prepared: boolean }) {
  return props.optimisticAccess.get(access.id) ?? access.prepared
}

function isDayPrepared(day: { lecturer_id: string; day: string; prepared: boolean }) {
  return props.optimisticDays.get(dayKey(day.lecturer_id, day.day)) ?? day.prepared
}

function formatDay(value: string) {
  return /^\d{4}-\d{2}-\d{2}$/.test(value) ? invoiceDate(value) : value
}
</script>

<template>
  <UCard
    v-if="
      course.access_checks?.length ||
      course.prepared_days?.length ||
      course.exam_decision ||
      course.teaching_outlines?.length
    "
    :class="portalCardClass({ accent: 'yellow' })"
    :ui="{ body: 'grid gap-3' }"
  >
    <div class="flex flex-wrap items-center justify-between gap-2">
      <h3 class="font-display text-base font-bold tracking-tight">Unterricht vorbereiten</h3>
      <UButton
        v-if="unpreparedDaysCount > 0"
        type="button"
        color="primary"
        variant="soft"
        size="sm"
        icon="i-lucide-check-circle-2"
        class="min-h-9 rounded-full"
        :disabled="busy || dayBulkBusy || hasWarning"
        @click="emit('markAllDaysPrepared')"
      >
        {{ dayBulkBusy ? 'Wird gespeichert …' : 'Alle Tage vorbereitet' }}
      </UButton>
    </div>
    <UAlert
      v-if="dayBulkNotice"
      color="success"
      variant="subtle"
      role="status"
      :description="dayBulkNotice"
    />
    <UAlert v-if="dayBulkError" color="warning" variant="subtle" role="status" :description="dayBulkError" />
    <div
      v-for="(access, idx) in course.access_checks"
      :key="access.id"
      class="flex flex-wrap items-center justify-between gap-2"
      :class="idx > 0 && 'border-t border-hairline/80 pt-2'"
    >
      <UCheckbox
        v-if="(actor === access.id || course.can_manage) && access.access_key"
        :model-value="isAccessPrepared(access)"
        :disabled="pendingAccess.has(access.id) || hasWarning"
        :label="`${access.display_name} · Zugang geprüft & vorhanden (z. B. Teams / Portal / Link)`"
        @update:model-value="(checked) => emit('toggleAccess', access.id, checked === true)"
      />
      <p v-else>{{ access.display_name }} · Zugang</p>
      <UBadge :color="isAccessPrepared(access) ? 'success' : 'warning'" variant="subtle">
        {{
          pendingAccess.has(access.id)
            ? 'Speichert …'
            : isAccessPrepared(access)
              ? 'Zugang geprüft'
              : 'Zugang offen'
        }}
      </UBadge>
    </div>
    <div
      v-for="day in course.prepared_days"
      :key="day.lecturer_id + day.day"
      class="flex flex-wrap items-center justify-between gap-2 border-t border-hairline/80 pt-2"
    >
      <UCheckbox
        v-if="actor === day.lecturer_id || course.can_manage"
        :model-value="isDayPrepared(day)"
        :disabled="pendingDays.has(dayKey(day.lecturer_id, day.day)) || dayBulkBusy || hasWarning"
        :label="`${day.display_name} · ${formatDay(day.day)} vorbereitet`"
        @update:model-value="(checked) => emit('toggleDay', day.day, day.lecturer_id, checked === true)"
      />
      <p v-else class="tabular-nums">{{ day.display_name }} · {{ formatDay(day.day) }}</p>
      <UBadge :color="isDayPrepared(day) ? 'success' : 'warning'" variant="subtle">
        {{
          pendingDays.has(dayKey(day.lecturer_id, day.day))
            ? 'Speichert …'
            : isDayPrepared(day)
              ? 'Vorbereitet'
              : 'Offen'
        }}
      </UBadge>
    </div>
    <div
      v-for="plan in course.teaching_outlines"
      :key="plan.lecturer_id"
      class="grid min-w-0 gap-2 border-t border-hairline/80 pt-3"
    >
      <p>Unterrichtsplan · {{ plan.display_name }} · {{ plan.document?.name ?? 'Offen' }}</p>
      <UButton
        v-if="plan.document"
        color="primary"
        variant="soft"
        size="sm"
        icon="i-lucide-download"
        class="min-h-9 justify-self-start rounded-full"
        :disabled="busy"
        @click="emit('outline', plan.lecturer_id)"
      >
        Unterrichtsplan herunterladen
      </UButton>
      <CourseAttachmentPicker
        v-if="plan.lecturer_id === actor && plan.can_upload"
        :disabled="busy || hasWarning"
        label="Unterrichtsplan hochladen"
        @upload="(entry) => emit('upload', entry)"
      />
    </div>
    <UAlert v-if="transferError" color="error" variant="subtle" role="alert" :description="transferError" />
    <slot name="exam" />
  </UCard>
</template>
