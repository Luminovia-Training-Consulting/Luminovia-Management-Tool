<script setup lang="ts">
import { CalendarDays, ClipboardCheck, Hourglass } from 'lucide-vue-next'
import { computed, ref } from 'vue'
import { useCourseQuery } from '~/composables/useCourseQuery'
import {
  readinessOverview,
  progressLabels,
  checkLabels,
  type ReadinessOverviewItem,
} from '~/lib/course-readiness'
import { courseTime } from '~/lib/course-library'
import { accentCardClass, featureAccent } from '~/lib/feature-accents'
import { cn } from '~/lib/utils'
import ProgressRing from '~/components/atoms/ProgressRing.vue'
import SearchField from '~/components/atoms/SearchField.vue'
import Badge from '~/components/ui/Badge.vue'
import Card from '~/components/ui/Card.vue'
import Checkbox from '~/components/ui/Checkbox.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
const past = ref(false)
const own = ref(false)
const search = ref('')
const { value, status, reload } = useCourseQuery(
  () => String(past.value),
  (ctx) => readinessOverview(ctx, past.value),
)
const rows = computed(() =>
  value.value?.filter(
    (item) =>
      (!own.value || item.is_mine) &&
      [item.title, item.organisation_name]
        .join(' ')
        .toLowerCase()
        .includes(search.value.trim().toLowerCase()),
  ),
)
const responsibilities = {
  management: 'Verwaltung',
  company: 'Unternehmen',
  lecturer: 'Dozent:in',
  assignee: 'Zuständige Person',
}
function statusVariant(state: string) {
  if (state === 'ready') return 'success'
  if (state === 'blocked') return 'destructive'
  return 'warning'
}
function ringStroke(state: string) {
  if (state === 'ready' || state === 'completed') return 'stroke-success'
  if (state === 'blocked') return 'stroke-danger'
  return 'stroke-calendar-yellow'
}
function openChecks(row: ReadinessOverviewItem) {
  return row.checks.filter((check) => check.applicable && !check.complete)
}
</script>
<template>
  <Card accent="blue" class="flex flex-wrap items-center gap-3 rounded-2xl p-4">
    <SearchField
      v-model="search"
      class="min-w-40 flex-1"
      label="Kurs oder Firma"
      placeholder="Kurs oder Firma suchen"
    /><Checkbox v-model="own">Meine Kurse</Checkbox
    ><Checkbox v-model="past">Vergangene einschließen</Checkbox>
  </Card>
  <AsyncState v-if="!rows" :state="status" @retry="reload" />
  <AsyncState v-else-if="!rows.length" state="empty" />
  <template v-else>
    <p class="text-sm text-muted-foreground tabular-nums" aria-live="polite">
      {{ rows.length }} {{ rows.length === 1 ? 'Kurs' : 'Kurse' }}
    </p>
    <ul class="grid gap-4 md:grid-cols-2">
      <li v-for="row in rows" :key="row.id" class="min-w-0">
        <NuxtLink
          :to="'/readiness/' + row.id"
          :class="
            cn(
              'group grid h-full gap-4 rounded-2xl border border-hairline/90 p-5 text-sm shadow-xs transition-all duration-200 hover:-translate-y-0.5 hover:shadow-md focus-visible:ring-2 focus-visible:ring-ring focus-visible:outline-none',
              accentCardClass(featureAccent(row.id)),
            )
          "
        >
          <div class="flex items-start justify-between gap-2">
            <span
              :class="cn('grid size-10 shrink-0 place-items-center rounded-xl', featureAccent(row.id).chip)"
            >
              <ClipboardCheck class="size-5" aria-hidden="true" />
            </span>
            <Badge :variant="statusVariant(row.status)" class="tabular-nums font-semibold">
              {{ progressLabels[row.status] }} · {{ row.percentage }} %
            </Badge>
          </div>
          <div class="grid min-w-0 gap-1 wrap-anywhere">
            <h3 class="font-display text-lg leading-snug font-bold tracking-tight group-hover:text-primary">
              {{ row.title }}
            </h3>
            <p class="text-muted-foreground">{{ row.organisation_name }}</p>
            <p v-if="row.starts_at" class="inline-flex items-center gap-2 tabular-nums">
              <CalendarDays :class="cn('size-4 shrink-0', featureAccent(row.id).ink)" aria-hidden="true" />
              {{ courseTime(row.starts_at, row.time_zone) }}
            </p>
            <p
              v-if="row.preparation_deadline"
              class="inline-flex items-center gap-2 text-muted-foreground tabular-nums"
            >
              <Hourglass :class="cn('size-4 shrink-0', featureAccent(row.id).ink)" aria-hidden="true" />
              Vorbereiten bis {{ courseTime(row.preparation_deadline, row.time_zone) }}
            </p>
          </div>
          <div class="flex items-center gap-4">
            <ProgressRing
              :value="row.percentage"
              :label="row.title + ' Fortschritt'"
              :stroke-class="ringStroke(row.status)"
            />
            <p class="font-medium tabular-nums">
              {{ row.completed_count }} von {{ row.applicable_count }} Schritten erledigt
            </p>
          </div>
          <ul v-if="openChecks(row).length" class="grid gap-1 text-muted-foreground">
            <li
              v-for="check in openChecks(row).slice(0, 3)"
              :key="check.code"
              class="flex items-center gap-2"
            >
              <span aria-hidden="true" class="size-1.5 shrink-0 rounded-full bg-warning" />
              {{ checkLabels[check.code] }} · {{ responsibilities[check.responsible] }}
            </li>
          </ul>
        </NuxtLink>
      </li>
    </ul>
  </template>
</template>
