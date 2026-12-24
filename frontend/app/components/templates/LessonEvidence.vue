<script setup lang="ts">
import { defineAsyncComponent } from 'vue'
import { CalendarDays, Clock, UserRound } from 'lucide-vue-next'
import Disclosure from '~/components/ui/Disclosure.vue'
import { useCourseQuery } from '~/composables/useCourseQuery'
import { states, outcomes, readEvidence, recordEvidence, type DeliveryAction } from '~/lib/session-delivery'
import { courseTime } from '~/lib/course-library'
import { invalidatePortalQueries } from '~/lib/query-client'
import AsyncState from '~/components/molecules/AsyncState.vue'
import CourseFeedback from '~/components/molecules/CourseFeedback.vue'
const LessonEvidenceEditor = defineAsyncComponent(
  () => import('~/components/organisms/LessonEvidenceEditor.vue'),
)
import Badge from '~/components/ui/Badge.vue'
import Card from '~/components/ui/Card.vue'
const props = defineProps<{ id: string }>()
const { value, status, reload, save, busy, notice, warning } = useCourseQuery(
  () => props.id,
  (ctx) => readEvidence(ctx, props.id),
  { cacheKey: 'lesson:evidence' },
)
function change(action: DeliveryAction) {
  void save(async (ctx, data) => {
    await recordEvidence(ctx, data.item, action)
    invalidatePortalQueries('cq:')
    invalidatePortalQueries('course-')
  })
}
function statusVariant(state: string) {
  if (state === 'confirmed' || state === 'customer_confirmed') return 'success'
  if (state === 'disputed' || state === 'missing' || state === 'correction_requested') return 'destructive'
  if (state === 'submitted') return 'info'
  return 'warning'
}
function cardAccent(state: string) {
  if (state === 'confirmed' || state === 'customer_confirmed') return 'mint' as const
  if (state === 'disputed' || state === 'missing' || state === 'correction_requested') return 'pink' as const
  return 'yellow' as const
}
</script>
<template>
  <CourseFeedback :notice="notice" :warning="warning" @reload="reload" />
  <AsyncState v-if="!value" :state="status" @retry="reload" />
  <Card
    v-else
    :accent="cardAccent(value.item.status)"
    class="grid min-w-0 gap-4 rounded-2xl wrap-anywhere text-sm"
  >
    <header class="space-y-1.5">
      <div class="flex flex-wrap items-center gap-2">
        <Badge :variant="statusVariant(value.item.status)">{{ states[value.item.status] }}</Badge>
        <Badge v-if="value.item.customer_confirmed" variant="success">Von der Firma bestätigt</Badge>
        <span class="inline-flex items-center gap-1.5 text-muted-foreground">
          <UserRound class="size-3.5 shrink-0 text-tone" aria-hidden="true" />
          {{ value.item.lecturer_name }}
        </span>
      </div>
      <h3 class="font-display text-xl font-semibold tracking-tight">{{ value.item.title }}</h3>
      <p class="flex items-center gap-1.5 text-muted-foreground tabular-nums">
        <CalendarDays class="size-3.5 shrink-0 text-tone" aria-hidden="true" />
        <span>
          {{ courseTime(value.item.scheduled_start, value.item.time_zone) }} –
          {{ courseTime(value.item.scheduled_end, value.item.time_zone) }} · {{ value.item.time_zone }}
        </span>
      </p>
      <p class="flex items-center gap-1.5 text-muted-foreground tabular-nums">
        <Clock class="size-3.5 shrink-0 text-tone" aria-hidden="true" />
        <span>
          Geplant {{ value.item.scheduled_minutes }} Min. · Tatsächlich {{ value.item.actual_minutes }} Min.
        </span>
      </p>
    </header>
    <section v-if="value.item.submission" class="grid gap-1.5 border-t border-hairline/80 pt-3">
      <h4 class="font-semibold">{{ outcomes[value.item.submission.outcome] }}</h4>
      <p
        v-if="value.item.submission.actual_start && value.item.submission.actual_end"
        class="text-muted-foreground tabular-nums"
      >
        {{ courseTime(value.item.submission.actual_start, value.item.submission.time_zone) }} –
        {{ courseTime(value.item.submission.actual_end, value.item.submission.time_zone) }}
      </p>
      <p v-if="value.item.submission.notes" class="whitespace-pre-wrap">{{ value.item.submission.notes }}</p>
      <p v-if="value.item.submission.correction_reason" class="text-muted-foreground">
        {{ value.item.submission.correction_reason }}
      </p>
    </section>
    <LessonEvidenceEditor :item="value.item" :disabled="busy || !!warning" @change="change" />
    <Disclosure v-if="value.history.events.length || value.history.submissions.length" label="Verlauf">
      <div
        v-for="event in value.history.events"
        :key="event.id"
        class="mt-2 flex flex-wrap items-center gap-2"
      >
        <span class="text-muted-foreground tabular-nums">{{
          courseTime(event.created_at, value.item.time_zone)
        }}</span>
        <Badge :variant="statusVariant(event.action)">{{ states[event.action] }}</Badge>
        <span v-if="event.note">{{ event.note }}</span>
      </div>
      <article
        v-for="row in value.history.submissions"
        :key="row.id"
        class="mt-3 grid gap-1 border-t border-hairline/80 pt-3"
      >
        <p class="font-medium tabular-nums">
          Version {{ row.revision }} · {{ outcomes[row.outcome] }} ·
          {{ courseTime(row.created_at, row.time_zone) }}
        </p>
        <p v-if="row.notes" class="whitespace-pre-wrap">{{ row.notes }}</p>
        <p v-if="row.correction_reason" class="text-muted-foreground">{{ row.correction_reason }}</p>
      </article>
    </Disclosure>
  </Card>
</template>
