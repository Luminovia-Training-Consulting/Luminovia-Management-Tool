<script setup lang="ts">
import { ArrowUpRight, CalendarCheck2 } from 'lucide-vue-next'
import { computed } from 'vue'
import {
  type Dashboard,
  type DashboardScope,
  type DashboardStep,
  type assignmentPreview,
} from '~/lib/dashboard'
import { checkLabels } from '~/lib/course-readiness'
import { dayKey } from '~/lib/agenda'
import { shortInstant } from '~/lib/review-command'
import { money } from '~/lib/finance'
import Card from '~/components/ui/Card.vue'
import Button from '~/components/ui/Button.vue'
import Badge from '~/components/ui/Badge.vue'
const props = defineProps<{
  summary: Dashboard
  dates: ReturnType<typeof assignmentPreview>
  scope: DashboardScope
  next?: DashboardStep
}>()
const offers = computed(() =>
  props.summary.suggestions.map((job) => {
    const candidate = (job as { course_run_id?: unknown }).course_run_id
    return {
      id: job.id,
      runId: typeof candidate === 'string' && candidate ? candidate : undefined,
      title: job.title,
      at: job.job_sessions[0]?.starts_at,
      zone: job.time_zone,
      available: job.open_positions,
    }
  }),
)
</script>
<template>
  <div v-if="dates.length || offers.length" class="grid min-w-0 gap-4">
    <Card v-if="dates.length" class="min-w-0">
      <div class="flex items-center justify-between gap-2">
        <h2 class="font-semibold">{{ scope.company ? 'Nächste Kurstermine' : 'Nächste Einsätze' }}</h2>
        <CalendarCheck2 class="size-5 shrink-0 text-calendar" aria-hidden="true" />
      </div>
      <ul class="mt-3 divide-y">
        <li v-for="(row, index) in dates" :key="row.id" class="py-2">
          <Button
            variant="ghost"
            class="h-auto w-full justify-start gap-3 px-1 text-left whitespace-normal"
            as-child
          >
            <NuxtLink
              :to="
                scope.company
                  ? { path: '/calendar', query: { day: dayKey(new Date(row.starts_at)), scope: 'courses' } }
                  : { path: '/orders', query: { job: row.job.id } }
              "
            >
              <span class="grid min-w-0 flex-1 gap-1">
                <time
                  :datetime="row.starts_at"
                  class="text-xs font-normal text-muted-foreground tabular-nums"
                  >{{ shortInstant(row.starts_at) }}</time
                >
                <span class="wrap-anywhere">{{ row.job.title }}</span>
                <span v-if="scope.teaching && row.fee" class="text-xs text-muted-foreground"
                  >{{ money(row.fee.total_amount, row.fee.currency) }} netto pro Auftrag</span
                >
              </span>
              <ArrowUpRight class="shrink-0 text-muted-foreground" aria-hidden="true" />
            </NuxtLink>
          </Button>
          <Button
            v-if="!index && next"
            variant="link"
            size="sm"
            as-child
            class="h-auto max-w-full justify-start px-1 text-left whitespace-normal"
          >
            <NuxtLink :to="{ path: '/readiness', query: { run: next.id } }">{{
              next.step ? 'Nächster Schritt · ' + checkLabels[next.step.code] : 'Vorbereitung ansehen'
            }}</NuxtLink>
          </Button>
        </li>
      </ul>
      <slot name="warnings" />
    </Card>
    <Card v-if="offers.length" class="min-w-0">
      <h2 class="font-semibold">
        {{
          scope.company
            ? 'Offene Ausschreibungen'
            : scope.teaching && summary.matching
              ? 'Passende Stellen'
              : 'Aktuelle Stellen'
        }}
      </h2>
      <ul class="mt-3 grid gap-2">
        <li v-for="offer in offers" :key="offer.id">
          <Button
            as-child
            variant="ghost"
            class="h-auto w-full justify-start gap-3 px-1 text-left whitespace-normal"
          >
            <NuxtLink
              :to="
                scope.company
                  ? offer.runId
                    ? { path: '/courses', query: { run: offer.runId } }
                    : '/courses'
                  : '/jobs/' + offer.id
              "
            >
              <span class="grid min-w-0 flex-1 gap-1">
                <span class="wrap-anywhere">{{ offer.title }}</span>
                <time v-if="offer.at" :datetime="offer.at" class="text-xs font-normal text-muted-foreground"
                  >{{ shortInstant(offer.at, offer.zone) }} · {{ offer.zone }}</time
                >
              </span>
              <Badge variant="secondary" class="shrink-0">{{ offer.available }} frei</Badge>
            </NuxtLink>
          </Button>
        </li>
      </ul>
    </Card>
  </div>
</template>
