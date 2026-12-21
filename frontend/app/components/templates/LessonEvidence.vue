<script setup lang="ts">
import Disclosure from '~/components/ui/Disclosure.vue'
import { useCourseQuery } from '~/composables/useCourseQuery'
import { states, outcomes, readEvidence, recordEvidence, type DeliveryAction } from '~/lib/session-delivery'
import { courseTime } from '~/lib/course-library'
import AsyncState from '~/components/molecules/AsyncState.vue'
import CourseFeedback from '~/components/molecules/CourseFeedback.vue'
import LessonEvidenceEditor from '~/components/organisms/LessonEvidenceEditor.vue'
import Card from '~/components/ui/Card.vue'
const props = defineProps<{ id: string }>()
const { value, status, reload, save, busy, notice, warning } = useCourseQuery(
  () => props.id,
  (ctx) => readEvidence(ctx, props.id),
)
function change(action: DeliveryAction) {
  void save((ctx, data) => recordEvidence(ctx, data.item, action))
}
</script>
<template>
  <CourseFeedback :notice="notice" :warning="warning" @reload="reload" />
  <AsyncState v-if="!value" :state="status" @retry="reload" />
  <Card v-else class="grid min-w-0 gap-4 wrap-anywhere text-sm">
    <header>
      <p class="text-muted-foreground">{{ states[value.item.status] }} · {{ value.item.lecturer_name }}</p>
      <h2 class="text-lg font-semibold">{{ value.item.title }}</h2>
      <p>
        {{ courseTime(value.item.scheduled_start, value.item.time_zone) }} –
        {{ courseTime(value.item.scheduled_end, value.item.time_zone) }} · {{ value.item.time_zone }}
      </p>
      <p>
        Geplant {{ value.item.scheduled_minutes }} Min. · Tatsächlich {{ value.item.actual_minutes }} Min.
      </p>
      <p v-if="value.item.customer_confirmed">Von der Firma bestätigt</p>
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
      <p v-for="event in value.history.events" :key="event.id" class="mt-2">
        {{ courseTime(event.created_at, value.item.time_zone) }} · {{ states[event.action] }} {{ event.note }}
      </p>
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
