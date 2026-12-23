<script setup lang="ts">
import type { SeriesDraft, SeriesResult } from '~/lib/course-planning'
import { getDateTimeFormatter } from '~/lib/format-cache'

const props = defineProps<{
  review: { body: SeriesDraft; request: string; result: SeriesResult }
  options?: { id: string; name: string }[]
}>()

const reasons = { session: 'Zeitüberschneidung', class: 'Klasse belegt', room: 'Raum belegt' }
const format = getDateTimeFormatter('de-DE', { dateStyle: 'medium', timeStyle: 'short' })
</script>

<template>
  <div class="space-y-4">
    <h3 class="font-semibold">
      {{ props.review.body.p_runs.length }} Durchführungen · {{ props.review.body.p_time_zone }}
    </h3>
    <p v-if="props.review.result.conflicts.length" role="alert" class="text-danger">
      Es bestehen Konflikte. Bitte passe die Termine an.
    </p>
    <ol class="space-y-4">
      <li
        v-for="(row, index) in props.review.body.p_runs"
        :key="index"
        class="rounded-lg border border-hairline p-3"
      >
        <h4 class="mb-1 font-medium">Durchführung {{ index + 1 }}</h4>
        <p v-if="row.class_id">{{ props.options?.find((item) => item.id === row.class_id)?.name }}</p>
        <p v-for="slot in row.sessions" :key="slot.starts_at" class="text-xs tabular-nums">
          {{ format.formatRange(new Date(slot.starts_at), new Date(slot.ends_at)) }}
        </p>
        <p
          v-for="conflict in props.review.result.conflicts.filter((c) => c.run_no === index + 1)"
          :key="conflict.session_no + '-' + conflict.reason"
          class="text-danger"
        >
          Termin {{ conflict.session_no }} · {{ reasons[conflict.reason] }}
        </p>
      </li>
    </ol>
  </div>
</template>
