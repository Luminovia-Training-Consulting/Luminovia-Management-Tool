<script setup lang="ts">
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
import { portalCardClass, toneAt, toneClass } from '~/lib/tones'
import { cn } from '~/lib/utils'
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
    <UCard v-if="dates.length" :class="cn('min-w-0', portalCardClass({ accent: 'peach' }))">
      <div class="flex items-center justify-between gap-2">
        <div class="flex items-center gap-3">
          <span class="grid size-10 shrink-0 place-items-center rounded-xl bg-tone/15 text-tone">
            <UIcon name="i-lucide-calendar-check-2" class="size-5" aria-hidden="true" />
          </span>
          <h2 class="font-display text-lg font-semibold tracking-tight">
            {{ scope.company ? 'Nächste Kurstermine' : 'Nächste Einsätze' }}
          </h2>
        </div>
      </div>
      <ul class="mt-4 divide-y divide-hairline">
        <li v-for="(row, index) in dates" :key="row.id" class="grid gap-1 py-2.5">
          <UButton
            color="neutral"
            variant="ghost"
            :to="
              scope.company
                ? { path: '/calendar', query: { day: dayKey(new Date(row.starts_at)), scope: 'courses' } }
                : { path: '/orders', query: { job: row.job.id } }
            "
            class="h-auto w-full justify-start rounded-xl px-2 py-2 text-left whitespace-normal"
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
              <UIcon name="i-lucide-arrow-up-right" class="size-4" />
            </span>
          </UButton>
          <UButton
            v-if="!index && next"
            color="primary"
            variant="soft"
            size="sm"
            trailing-icon="i-lucide-arrow-right"
            :to="{ path: '/readiness', query: { run: next.id } }"
            class="h-auto w-fit max-w-full justify-start rounded-full text-left whitespace-normal"
          >
            {{ next.step ? 'Nächster Schritt · ' + checkLabels[next.step.code] : 'Vorbereitung ansehen' }}
          </UButton>
        </li>
      </ul>
      <slot name="warnings" />
    </UCard>
    <UCard v-if="offers.length" :class="cn('min-w-0', portalCardClass({ accent: 'mint' }))">
      <div class="flex flex-wrap items-center justify-between gap-2">
        <div class="flex items-center gap-3">
          <span class="grid size-10 shrink-0 place-items-center rounded-xl bg-tone/15 text-tone">
            <UIcon name="i-lucide-briefcase-business" class="size-5" aria-hidden="true" />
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
        <UButton
          color="neutral"
          variant="ghost"
          size="sm"
          trailing-icon="i-lucide-arrow-right"
          :to="scope.company ? '/courses' : '/jobs'"
          class="rounded-full"
        >
          {{ scope.company ? 'Kurse ansehen' : 'Aufträge ansehen' }}
        </UButton>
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
              <UBadge color="success" variant="subtle">{{ offer.available }} frei</UBadge>
              <span
                aria-hidden="true"
                class="grid size-8 place-items-center rounded-full bg-primary/15 text-primary transition-colors group-hover:bg-primary group-hover:text-primary-foreground"
              >
                <UIcon name="i-lucide-arrow-up-right" class="size-4" />
              </span>
            </span>
          </NuxtLink>
        </li>
      </ul>
    </UCard>
  </div>
</template>
