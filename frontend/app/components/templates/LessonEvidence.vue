<script setup lang="ts">
import Disclosure from '~/components/ui/Disclosure.vue'
import { useCourseQuery } from '~/composables/useCourseQuery'
import { states, outcomes, readEvidence, recordEvidence, type DeliveryAction } from '~/lib/session-delivery'
import { courseTime } from '~/lib/course-library'
import AsyncState from '~/components/molecules/AsyncState.vue'
import CourseFeedback from '~/components/molecules/CourseFeedback.vue'
import LessonEvidenceEditor from '~/components/organisms/LessonEvidenceEditor.vue'
import Badge from '~/components/ui/Badge.vue'
import Card from '~/components/ui/Card.vue'
const props = defineProps<{ id: string }>()
const { value, status, reload, save, busy, notice, warning } = useCourseQuery(
  () => props.id,
  (ctx) => readEvidence(ctx, props.id),
)
function change(action: DeliveryAction) {
  void save((ctx, data) => recordEvidence(ctx, data.item, action))
}
function statusVariant(state: string) {
  if (state === 'confirmed' || state === 'customer_confirmed') return 'success'
  if (state === 'disputed' || state === 'missing' || state === 'correction_requested') return 'destructive'
  if (state === 'submitted') return 'info'
  return 'warning'
}
</script>
<template>
  <CourseFeedback :notice="notice" :warning="warning" @reload="reload" />
  <AsyncState v-if="!value" :state="status" @retry="reload" />
  <Card v-else class="grid min-w-0 gap-4 wrap-anywhere text-sm">
    <header class="space-y-1.5">
      <div class="flex flex-wrap items-center gap-2">
        <Badge :variant="statusVariant(value.item.status)">{{ states[value.item.status] }}</Badge>
        <Badge v-if="value.item.customer_confirmed" variant="success">Von der Firma bestätigt</Badge>
        <span class="text-muted-foreground">{{ value.item.lecturer_name }}</span>
      </div>
      <h2 class="text-lg font-semibold">{{ value.item.title }}</h2>
      <p>
        {{ courseTime(value.item.scheduled_start, value.item.time_zone) }} –
        {{ courseTime(value.item.scheduled_end, value.item.time_zone) }} · {{ value.item.time_zone }}
      </p>
      <p>
        Geplant {{ value.item.scheduled_minutes }} Min. · Tatsächlich {{ value.item.actual_minutes }} Min.
      </p>
    </header>
    <section v-if="value.item.submission" class="border-t pt-3">
      <h3 class="font-semibold">{{ outcomes[value.item.submission.outcome] }}</h3>
      <p v-if="value.item.submission.actual_start && value.item.submission.actual_end">
        {{ courseTime(value.item.submission.actual_start, value.item.submission.time_zone) }} –
        {{ courseTime(value.item.submission.actual_end, value.item.submission.time_zone) }}
      </p>
      <p class="whitespace-pre-wrap">{{ value.item.submission.notes }}</p>
      <p>{{ value.item.submission.correction_reason }}</p>
    </section>
    <LessonEvidenceEditor :item="value.item" :disabled="busy || !!warning" @change="change" />
    <Disclosure v-if="value.history.events.length || value.history.submissions.length" label="Verlauf">
      <div
        v-for="event in value.history.events"
        :key="event.id"
        class="mt-2 flex flex-wrap items-center gap-2"
      >
        <span class="text-muted-foreground">{{ courseTime(event.created_at, value.item.time_zone) }}</span>
        <Badge :variant="statusVariant(event.action)">{{ states[event.action] }}</Badge>
        <span v-if="event.note">{{ event.note }}</span>
      </div>
      <article v-for="row in value.history.submissions" :key="row.id" class="mt-3 border-t pt-3">
        <p>
          Version {{ row.revision }} · {{ outcomes[row.outcome] }} ·
          {{ courseTime(row.created_at, row.time_zone) }}
        </p>
        <p>{{ row.notes }}</p>
        <p>{{ row.correction_reason }}</p>
      </article>
    </Disclosure>
  </Card>
</template>
