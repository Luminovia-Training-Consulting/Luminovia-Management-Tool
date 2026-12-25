<script setup lang="ts">
import ProgressRing from '~/components/atoms/ProgressRing.vue'
import {
  readinessIsOverdue,
  readinessOpenChecks,
  readinessResponsibilities,
  readinessRingStroke,
  readinessStatusColor,
} from '~/composables/readiness/useReadinessList'
import { courseTime } from '~/lib/course-library'
import { checkLabels, progressLabels, type ReadinessOverviewItem } from '~/lib/course-readiness'
import { accentCardClass, featureAccent } from '~/lib/feature-accents'
import { cn } from '~/lib/utils'

defineProps<{
  rows: readonly ReadinessOverviewItem[]
  selectionMode: boolean
  selectedIds: readonly string[]
}>()

const emit = defineEmits<{
  shiftPointerdown: [shiftKey: boolean]
  toggleSelect: [id: string, checked: boolean]
}>()
</script>

<template>
  <p class="text-sm text-muted tabular-nums" aria-live="polite">
    {{ rows.length }} {{ rows.length === 1 ? 'Kurs' : 'Kurse' }}
  </p>
  <ul class="grid gap-4 md:grid-cols-2">
    <li v-for="row in rows" :key="row.id" class="list-row-virtual relative min-w-0">
      <div
        :class="
          cn(
            'group grid h-full gap-4 rounded-2xl border border-hairline/90 p-5 text-sm shadow-xs transition-all duration-200 hover:-translate-y-0.5 hover:shadow-md',
            accentCardClass(featureAccent(row.id)),
          )
        "
      >
        <div class="flex items-start justify-between gap-2">
          <div class="flex items-center gap-2">
            <span
              v-if="selectionMode || selectedIds.length > 0"
              class="shrink-0"
              @pointerdown="emit('shiftPointerdown', $event.shiftKey)"
            >
              <UCheckbox
                :model-value="selectedIds.includes(row.id)"
                :aria-label="row.title + ' auswählen'"
                class="min-h-6 gap-0"
                @update:model-value="emit('toggleSelect', row.id, $event === true)"
              />
            </span>
            <span
              :class="cn('grid size-10 shrink-0 place-items-center rounded-xl', featureAccent(row.id).chip)"
            >
              <UIcon name="i-lucide-clipboard-check" class="size-5" aria-hidden="true" />
            </span>
          </div>
          <UBadge
            :color="readinessStatusColor(row.status)"
            variant="subtle"
            class="tabular-nums font-semibold"
          >
            {{ progressLabels[row.status] }} · {{ row.percentage }} %
          </UBadge>
        </div>
        <NuxtLink
          :to="'/readiness/' + row.id"
          class="grid min-w-0 gap-3 focus-visible:ring-2 focus-visible:ring-ring focus-visible:outline-none"
        >
          <div class="grid min-w-0 gap-1 wrap-anywhere">
            <h3 class="font-display text-lg leading-snug font-bold tracking-tight group-hover:text-primary">
              {{ row.title }}
            </h3>
            <p class="text-muted">{{ row.organisation_name ?? 'Freier Kurs' }}</p>
            <p v-if="row.starts_at" class="inline-flex items-center gap-2 tabular-nums">
              <UIcon
                name="i-lucide-calendar-days"
                :class="cn('size-4 shrink-0', featureAccent(row.id).ink)"
                aria-hidden="true"
              />
              {{ courseTime(row.starts_at, row.time_zone) }}
            </p>
            <p
              v-if="row.preparation_deadline"
              class="inline-flex flex-wrap items-center gap-2 text-muted tabular-nums"
            >
              <UIcon
                name="i-lucide-hourglass"
                :class="cn('size-4 shrink-0', featureAccent(row.id).ink)"
                aria-hidden="true"
              />
              <span>Vorbereiten bis {{ courseTime(row.preparation_deadline, row.time_zone) }}</span>
              <UBadge v-if="readinessIsOverdue(row)" color="error" variant="subtle" class="text-xs"
                >Überfällig</UBadge
              >
            </p>
          </div>
          <div class="flex items-center gap-4">
            <ProgressRing
              :value="row.percentage"
              :label="row.title + ' Fortschritt'"
              :stroke-class="readinessRingStroke(row.status)"
            />
            <p class="font-medium tabular-nums">
              {{ row.completed_count }} von {{ row.applicable_count }} Schritten erledigt
            </p>
          </div>
          <ul v-if="readinessOpenChecks(row).length" class="grid gap-1 text-muted">
            <li
              v-for="check in readinessOpenChecks(row).slice(0, 3)"
              :key="check.code"
              class="flex items-center gap-2"
            >
              <span aria-hidden="true" class="size-1.5 shrink-0 rounded-full bg-warning" />
              {{ checkLabels[check.code] }} · {{ readinessResponsibilities[check.responsible] }}
            </li>
            <li v-if="readinessOpenChecks(row).length > 3" class="pt-0.5">
              <UBadge color="neutral" variant="outline" class="text-xs tabular-nums">
                +{{ readinessOpenChecks(row).length - 3 }} weitere
              </UBadge>
            </li>
          </ul>
        </NuxtLink>
        <div class="mt-auto flex flex-wrap gap-2 pt-1">
          <UButton
            :to="'/readiness/' + row.id"
            size="sm"
            color="warning"
            variant="outline"
            class="min-h-9 rounded-full border-calendar-peach/55 bg-calendar-peach/10 text-calendar-peach hover:border-calendar-peach hover:bg-calendar-peach/20"
          >
            Vorbereitung öffnen
          </UButton>
          <UButton
            :to="{ path: '/courses', query: { run: row.id } }"
            size="sm"
            color="neutral"
            variant="outline"
            icon="i-lucide-external-link"
            class="min-h-9 rounded-full"
          >
            Kurs öffnen
          </UButton>
        </div>
      </div>
    </li>
  </ul>
</template>
