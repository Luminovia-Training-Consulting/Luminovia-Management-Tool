<script setup lang="ts">
import { courseTime, courseTitle, type CourseSummary } from '~/lib/course-library'
import { accentCardClass, featureAccent } from '~/lib/feature-accents'
import { cn } from '~/lib/utils'

defineProps<{
  runs: readonly CourseSummary[]
}>()
</script>

<template>
  <p class="text-sm text-muted tabular-nums" aria-live="polite">
    {{ runs.length }} {{ runs.length === 1 ? 'Kurs' : 'Kurse' }}
  </p>
  <ul class="grid gap-4 md:grid-cols-2">
    <li v-for="run in runs" :key="run.id" class="list-row-virtual min-w-0">
      <article
        :class="
          cn(
            'grid h-full gap-4 rounded-2xl border border-hairline/90 p-5 text-sm shadow-xs',
            accentCardClass(featureAccent(run.id)),
          )
        "
      >
        <div class="flex items-start justify-between gap-2">
          <span
            :class="cn('grid size-10 shrink-0 place-items-center rounded-xl', featureAccent(run.id).chip)"
          >
            <UIcon name="i-lucide-clipboard-check" class="size-5" aria-hidden="true" />
          </span>
          <UBadge
            :color="run.archived_at ? 'neutral' : run.published ? 'success' : 'neutral'"
            :variant="run.archived_at ? 'outline' : run.published ? 'subtle' : 'soft'"
          >
            {{ run.archived_at ? 'Archiviert' : run.published ? 'Veröffentlicht' : 'Entwurf' }}
          </UBadge>
        </div>
        <div class="grid min-w-0 gap-1 wrap-anywhere">
          <h3 class="font-display text-lg leading-snug font-bold tracking-tight">
            {{ courseTitle(run) }}
          </h3>
          <p v-if="run.organisations?.name" class="text-muted">{{ run.organisations.name }}</p>
          <p v-if="run.course_sessions[0]" class="inline-flex items-center gap-2 tabular-nums">
            <UIcon
              name="i-lucide-calendar-days"
              :class="cn('size-4 shrink-0', featureAccent(run.id).ink)"
              aria-hidden="true"
            />
            {{ courseTime(run.course_sessions[0].starts_at, run.time_zone) }}
          </p>
        </div>
        <div class="mt-auto flex flex-wrap gap-2">
          <UButton
            :to="'/readiness/' + run.id"
            size="sm"
            color="warning"
            variant="outline"
            class="min-h-9 rounded-full border-calendar-peach/55 bg-calendar-peach/10 text-calendar-peach hover:border-calendar-peach hover:bg-calendar-peach/20"
          >
            Vorbereitung öffnen
          </UButton>
          <UButton
            :to="{ path: '/courses', query: { run: run.id } }"
            size="sm"
            color="neutral"
            variant="outline"
            icon="i-lucide-external-link"
            class="min-h-9 rounded-full"
          >
            Kurs öffnen
          </UButton>
        </div>
      </article>
    </li>
  </ul>
</template>
