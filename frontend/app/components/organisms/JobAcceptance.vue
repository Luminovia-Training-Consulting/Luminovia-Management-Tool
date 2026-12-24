<script setup lang="ts">
import { computed } from 'vue'
import { featureAccent } from '~/lib/feature-accents'
import { getDateTimeFormatter } from '~/lib/format-cache'
import type { ClaimCheck } from '~/lib/job-claim'
import { portalCardClass } from '~/lib/tones'
import { cn } from '~/lib/utils'

const props = defineProps<{
  review: ClaimCheck
  busy: boolean
  version?: number
  notice: string
  courseRunId?: string | null
}>()
defineEmits<{ accept: []; retry: [] }>()
const agreed = defineModel<boolean>({ required: true })
const accent = featureAccent('blue')
const dateFormat = getDateTimeFormatter('de-DE', { dateStyle: 'medium', timeStyle: 'short' })

const acceptedJobId = computed(() =>
  props.review.state === 'accepted' ? (props.review.allocation?.job_id ?? props.review.jobId) : undefined,
)
const acceptedCourseRunId = computed(() =>
  props.review.state === 'accepted' ? (props.courseRunId ?? props.review.courseRunId ?? null) : null,
)
const confirmedAtLabel = computed(() => {
  if (props.review.state !== 'accepted') return ''
  const stamp = props.review.allocation?.created_at ?? props.review.confirmedAt
  if (!stamp) return ''
  const parsed = new Date(stamp)
  return Number.isNaN(parsed.getTime()) ? '' : dateFormat.format(parsed)
})
const confirmedSessionCount = computed(() =>
  props.review.state === 'accepted' ? (props.review.allocation?.assignment_sessions.length ?? 0) : 0,
)
</script>
<template>
  <UCard :class="[portalCardClass({ accent: 'blue' }), 'rounded-2xl text-sm']" :ui="{ body: 'grid gap-4' }">
    <div class="grid gap-2">
      <h3 class="flex items-center gap-2.5 font-display text-lg font-bold tracking-tight">
        <span
          :class="
            cn(
              'grid size-8 shrink-0 place-items-center rounded-xl',
              review.state === 'accepted' ? 'bg-success/15 text-success' : accent.chip,
            )
          "
        >
          <UIcon
            v-if="review.state === 'accepted'"
            name="i-lucide-circle-check"
            class="size-4"
            aria-hidden="true"
          />
          <UIcon v-else name="i-lucide-handshake" class="size-4" aria-hidden="true" />
        </span>
        {{ review.state === 'accepted' ? 'Von mir übernommen' : 'Auftrag übernehmen' }}
      </h3>
      <UBadge v-if="review.state === 'accepted'" color="success" variant="soft" class="justify-self-start">
        Bestätigt · Von Ihnen übernommen
      </UBadge>
    </div>
    <UAlert v-if="notice" color="info" variant="subtle" role="status" :description="notice" />
    <template v-if="review.state === 'accepted'">
      <p class="text-sm text-muted-foreground">
        Dieser Auftrag ist verbindlich für Sie bestätigt.
        <template v-if="confirmedAtLabel"> Bestätigt am {{ confirmedAtLabel }}.</template>
        <template v-if="confirmedSessionCount > 0">
          {{
            confirmedSessionCount === 1
              ? ' 1 bestätigter Termin.'
              : ` ${confirmedSessionCount} bestätigte Termine.`
          }}
        </template>
      </p>
      <div class="flex flex-wrap gap-2">
        <UButton
          v-if="acceptedJobId"
          :to="{ path: '/orders', query: { job: acceptedJobId } }"
          color="primary"
          variant="soft"
          class="rounded-full ring-1 ring-inset ring-primary/25"
        >
          Bestätigten Auftrag öffnen
        </UButton>
        <UButton
          v-if="acceptedCourseRunId"
          :to="{ path: '/courses', query: { run: acceptedCourseRunId, view: 'course' } }"
          color="neutral"
          variant="outline"
          icon="i-lucide-book-open"
          class="rounded-full"
        >
          Zum Kurs
        </UButton>
      </div>
    </template>
    <UAlert
      v-else-if="review.state === 'conflict' || review.state === 'restricted' || review.state === 'closed'"
      :color="review.state === 'conflict' ? 'error' : review.state === 'restricted' ? 'info' : 'neutral'"
      variant="subtle"
      :role="review.state === 'conflict' ? 'alert' : 'status'"
      :icon="review.state === 'conflict' ? 'i-lucide-circle-alert' : 'i-lucide-info'"
      :description="
        review.state === 'conflict'
          ? 'Es gibt eine Überschneidung mit einem anderen Auftrag.'
          : review.state === 'restricted'
            ? 'Dieser Auftrag kann nicht selbst angenommen werden.'
            : 'Aktuell ist keine Annahme möglich.'
      "
    />
    <template v-else>
      <UCheckbox
        v-model="agreed"
        :disabled="busy"
        class="min-h-11 w-full rounded-xl border border-input bg-card px-3 py-2.5 text-left transition-colors hover:border-foreground/30"
      >
        <template #label> Ich akzeptiere die Termine und Konditionen (Version {{ version }}). </template>
      </UCheckbox>
      <UButton
        color="primary"
        variant="solid"
        class="h-11 w-full justify-center rounded-full bg-linear-110 from-brand to-brand-deep text-white shadow-sm shadow-brand/25 hover:shadow-md hover:brightness-110"
        :disabled="busy || !agreed"
        @click="$emit('accept')"
        >{{ busy ? 'Wird geprüft …' : 'Auftrag verbindlich annehmen' }}</UButton
      >
    </template>
    <UButton
      v-if="notice && review.state !== 'accepted'"
      color="primary"
      variant="link"
      class="rounded-full"
      :disabled="busy"
      @click="$emit('retry')"
      >Angebot neu prüfen</UButton
    >
  </UCard>
</template>
