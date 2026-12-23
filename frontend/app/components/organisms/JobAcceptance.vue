<script setup lang="ts">
import { computed } from 'vue'
import { RouterLink } from 'vue-router'
import { BookOpen, Check, CheckCircle2, CircleAlert, Handshake } from 'lucide-vue-next'
import Alert from '~/components/ui/Alert.vue'
import Badge from '~/components/ui/Badge.vue'
import Button from '~/components/ui/Button.vue'
import Card from '~/components/ui/Card.vue'
import { featureAccent } from '~/lib/feature-accents'
import { getDateTimeFormatter } from '~/lib/format-cache'
import type { ClaimCheck } from '~/lib/job-claim'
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
  <Card accent="blue" class="grid gap-4 rounded-2xl text-sm">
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
          <CheckCircle2 v-if="review.state === 'accepted'" class="size-4" aria-hidden="true" />
          <Handshake v-else class="size-4" aria-hidden="true" />
        </span>
        {{ review.state === 'accepted' ? 'Von mir übernommen' : 'Auftrag übernehmen' }}
      </h3>
      <Badge v-if="review.state === 'accepted'" variant="success" class="justify-self-start">
        Bestätigt · Von Ihnen übernommen
      </Badge>
    </div>
    <Alert v-if="notice" tone="info">{{ notice }}</Alert>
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
        <Button v-if="acceptedJobId" as-child variant="tinted" shape="pill">
          <RouterLink :to="{ path: '/orders', query: { job: acceptedJobId } }">
            Bestätigten Auftrag öffnen
          </RouterLink>
        </Button>
        <Button v-if="acceptedCourseRunId" as-child variant="outline" shape="pill">
          <RouterLink :to="{ path: '/courses', query: { run: acceptedCourseRunId, view: 'course' } }">
            <BookOpen class="size-4" aria-hidden="true" />
            Zum Kurs
          </RouterLink>
        </Button>
      </div>
    </template>
    <Alert
      v-else-if="review.state === 'conflict' || review.state === 'restricted' || review.state === 'closed'"
      tone="destructive"
      class="flex items-start gap-2"
    >
      <CircleAlert class="mt-0.5 size-4 shrink-0" aria-hidden="true" />
      <span v-if="review.state === 'conflict'">Es gibt eine Überschneidung mit einem anderen Auftrag.</span>
      <span v-else-if="review.state === 'restricted'"
        >Dieser Auftrag kann nicht selbst angenommen werden.</span
      >
      <span v-else>Aktuell ist keine Annahme möglich.</span>
    </Alert>
    <template v-else>
      <Button
        role="checkbox"
        :aria-checked="agreed"
        :disabled="busy"
        variant="outline"
        class="h-auto w-full justify-start gap-3 rounded-xl py-3 text-left whitespace-normal"
        @click="agreed = !agreed"
      >
        <span
          :class="
            cn(
              'grid size-5 shrink-0 place-items-center rounded-md border border-hairline transition-colors',
              agreed && 'border-primary bg-primary text-primary-foreground',
            )
          "
          ><Check v-if="agreed" class="size-3.5" aria-hidden="true"
        /></span>
        Ich akzeptiere die Termine und Konditionen (Version {{ version }}).
      </Button>
      <Button
        variant="brand"
        shape="pill"
        class="h-11 w-full"
        :disabled="busy || !agreed"
        @click="$emit('accept')"
        >{{ busy ? 'Wird geprüft …' : 'Auftrag verbindlich annehmen' }}</Button
      >
    </template>
    <Button
      v-if="notice && review.state !== 'accepted'"
      variant="link"
      shape="pill"
      :disabled="busy"
      @click="$emit('retry')"
      >Angebot neu prüfen</Button
    >
  </Card>
</template>
