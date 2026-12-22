<script setup lang="ts">
import { ArrowRight, ArrowUpRight, BriefcaseBusiness, CalendarCheck2 } from 'lucide-vue-next'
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
import { toneAt, toneClass } from '~/lib/tones'
import { cn } from '~/lib/utils'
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
  props.summary.suggestions.map((job) => ({
    id: job.id,
    runId: job.course_run_id || undefined,
    title: job.title,
    at: job.job_sessions[0]?.starts_at,
    zone: job.time_zone,
    available: job.open_positions,
  })),
)
</script>
<template>
  <div v-if="dates.length || offers.length" class="grid min-w-0 gap-4">
    <Card v-if="dates.length" accent="peach" class="min-w-0 rounded-2xl">
      <div class="flex items-center justify-between gap-2">
        <div class="flex items-center gap-3">
          <span class="grid size-10 shrink-0 place-items-center rounded-xl bg-tone/15 text-tone">
            <CalendarCheck2 class="size-5" aria-hidden="true" />
          </span>
          <h2 class="font-display text-lg font-semibold tracking-tight">
            {{ scope.company ? 'Nächste Kurstermine' : 'Nächste Einsätze' }}
          </h2>
        </div>
      </div>
      <ul class="mt-4 divide-y divide-hairline">
        <li v-for="(row, index) in dates" :key="row.id" class="grid gap-1 py-2.5">
          <Button
            variant="ghost"
            class="h-auto w-full justify-start rounded-xl px-2 py-2 text-left whitespace-normal"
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
                <span class="font-display font-semibold wrap-anywhere">{{ row.job.title }}</span>
                <span v-if="scope.teaching && row.fee" class="text-xs text-muted-foreground"
                  >{{ money(row.fee.total_amount, row.fee.currency) }} netto pro Auftrag</span
                >
              </span>
              <span
                aria-hidden="true"
                class="grid size-8 shrink-0 place-items-center rounded-full bg-tone/15 text-tone"
              >
                <ArrowUpRight class="size-4" />
              </span>
            </NuxtLink>
          </Button>
          <Button
            v-if="!index && next"
            variant="tinted"
            shape="pill"
            size="sm"
            as-child
            class="h-auto w-fit max-w-full justify-start text-left whitespace-normal"
          >
            <NuxtLink :to="{ path: '/readiness', query: { run: next.id } }"
              >{{ next.step ? 'Nächster Schritt · ' + checkLabels[next.step.code] : 'Vorbereitung ansehen' }}
              <ArrowRight aria-hidden="true"
            /></NuxtLink>
          </Button>
        </li>
      </ul>
      <slot name="warnings" />
    </Card>
    <Card v-if="offers.length" accent="mint" class="min-w-0 rounded-2xl">
      <div class="flex flex-wrap items-center justify-between gap-2">
        <div class="flex items-center gap-3">
          <span class="grid size-10 shrink-0 place-items-center rounded-xl bg-tone/15 text-tone">
            <BriefcaseBusiness class="size-5" aria-hidden="true" />
          </span>
          <h2 class="font-display text-lg font-semibold tracking-tight">
            {{
              scope.company
                ? 'Offene Ausschreibungen'
                : scope.teaching && summary.matching
                  ? 'Passende Stellen'
                  : 'Aktuelle Stellen'
            }}
          </h2>
        </div>
        <Button as-child variant="ghost" shape="pill" size="sm">
          <NuxtLink :to="scope.company ? '/courses' : '/jobs'"
            >{{ scope.company ? 'Kurse ansehen' : 'Aufträge ansehen' }} <ArrowRight aria-hidden="true"
          /></NuxtLink>
        </Button>
      </div>
      <ul class="mt-4 grid gap-2.5">
        <li v-for="(offer, index) in offers" :key="offer.id">
          <NuxtLink
            :to="
              scope.company
                ? offer.runId
                  ? { path: '/courses', query: { run: offer.runId } }
                  : '/courses'
                : '/jobs/' + offer.id
            "
            :class="
              cn(
                'group flex items-center justify-between gap-3 rounded-xl border border-hairline/90 border-t-[3px] border-t-tone bg-surface-muted/40 p-3.5 text-left transition-all duration-150 hover:-translate-y-0.5 hover:border-tone/50 hover:bg-tone/10 hover:shadow-sm motion-reduce:hover:translate-y-0 focus-visible:ring-2 focus-visible:ring-ring focus-visible:outline-none',
                toneClass[toneAt(index)],
              )
            "
          >
            <span class="grid min-w-0 flex-1 gap-1">
              <span class="font-display text-sm font-semibold wrap-anywhere">{{ offer.title }}</span>
              <time v-if="offer.at" :datetime="offer.at" class="text-xs font-normal text-muted-foreground"
                >{{ shortInstant(offer.at, offer.zone) }} · {{ offer.zone }}</time
              >
            </span>
            <span class="flex shrink-0 items-center gap-2">
              <Badge variant="success">{{ offer.available }} frei</Badge>
              <span
                aria-hidden="true"
                class="grid size-8 place-items-center rounded-full bg-primary/15 text-primary transition-colors group-hover:bg-primary group-hover:text-primary-foreground"
              >
                <ArrowUpRight class="size-4" />
              </span>
            </span>
          </NuxtLink>
        </li>
      </ul>
    </Card>
  </div>
</template>
