<script setup lang="ts">
import { ArrowUpRight, CalendarDays, GraduationCap, MapPin, Monitor, UserRound } from 'lucide-vue-next'
import { computed, inject, type ShallowRef } from 'vue'
import Badge from '~/components/ui/Badge.vue'
import Button from '~/components/ui/Button.vue'
import {
  courseOfferBadge,
  courseStatus,
  courseTime,
  showCourseStatusBadge,
  type CourseEntry,
} from '~/lib/course-library'
import { accentCardClass, featureAccent } from '~/lib/feature-accents'
import { cn } from '~/lib/utils'

type CourseRowReadiness = {
  id: string
  percentage: number
  completed_count: number
  applicable_count: number
  status?: 'ready' | 'attention_required' | 'blocked' | 'completed'
}

const readinessKey = Symbol.for('luminovia.courseReadinessMap')
const props = defineProps<{ entry: CourseEntry; active: boolean }>()
defineEmits<{ select: [id: string] }>()
const readinessMap = inject<ShallowRef<ReadonlyMap<string, CourseRowReadiness>> | undefined>(
  readinessKey,
  undefined,
)
const accent = computed(() => featureAccent(props.entry.row.id))
const offer = computed(() => courseOfferBadge(props.entry.row))
const showStatus = computed(() => showCourseStatusBadge(props.entry.row, offer.value))
const readinessBadge = computed(() => {
  const item = readinessMap?.value.get(props.entry.row.id)
  if (!item) return undefined
  const detail = `Vorbereitung: ${item.completed_count} von ${item.applicable_count} (${item.percentage}%)`
  if (item.status === 'blocked') return { label: 'Blockiert', variant: 'destructive' as const, detail }
  if (item.completed_count >= item.applicable_count || item.percentage >= 100) {
    return { label: 'Bereit', variant: 'success' as const, detail }
  }
  return { label: 'Offen', variant: 'warning' as const, detail }
})
</script>

<template>
  <Button
    variant="ghost"
    :class="
      cn(
        'list-row-virtual group flex h-full w-full flex-col items-stretch justify-start gap-3 rounded-2xl border border-hairline/90 p-5 text-left font-normal whitespace-normal shadow-xs transition-all duration-200 hover:-translate-y-0.5 hover:bg-transparent hover:shadow-md',
        accentCardClass(accent),
        active && 'ring-2 ring-primary/45',
      )
    "
    :aria-current="active ? 'true' : undefined"
    @click="$emit('select', entry.row.id)"
  >
    <span class="flex items-start justify-between gap-2">
      <span :class="cn('grid size-10 shrink-0 place-items-center rounded-xl', accent.chip)">
        <GraduationCap class="size-5" aria-hidden="true" />
      </span>
      <span class="flex flex-wrap justify-end gap-1.5">
        <Badge :variant="offer.variant" class="rounded-full px-2.5 font-semibold">{{ offer.label }}</Badge>
        <Badge
          v-if="showStatus"
          :variant="entry.row.archived_at ? 'outline' : entry.row.published ? 'success' : 'secondary'"
          class="rounded-full px-2.5 font-semibold"
        >
          {{ courseStatus(entry.row) }}
        </Badge>
        <Badge
          v-if="readinessBadge"
          :variant="readinessBadge.variant"
          :title="readinessBadge.detail"
          class="rounded-full px-2.5 font-semibold"
        >
          {{ readinessBadge.label }}
        </Badge>
      </span>
    </span>
    <span class="grid min-w-0 gap-1">
      <span
        class="font-display text-base leading-snug font-bold tracking-tight wrap-anywhere text-foreground"
        >{{ entry.title }}</span
      >
      <span v-if="entry.row.organisations" class="text-sm text-muted-foreground wrap-anywhere">
        {{ entry.row.organisations.name }}
      </span>
      <span
        v-if="entry.row.course_template_summary?.description"
        class="line-clamp-2 text-xs text-muted-foreground"
      >
        {{ entry.row.course_template_summary.description }}
      </span>
    </span>
    <span class="mt-auto flex items-end justify-between gap-3 border-t border-hairline pt-3">
      <span class="grid min-w-0 gap-1 text-xs text-muted-foreground">
        <span class="inline-flex items-center gap-1.5">
          <CalendarDays :class="cn('size-4 shrink-0', accent.ink)" aria-hidden="true" />
          {{
            entry.row.course_sessions[0]
              ? courseTime(entry.row.course_sessions[0].starts_at, entry.row.time_zone)
              : 'Termin offen'
          }}
        </span>
        <span v-if="entry.lecturers.length" class="inline-flex min-w-0 items-center gap-1.5">
          <UserRound :class="cn('size-4 shrink-0', accent.ink)" aria-hidden="true" />
          <span class="truncate">{{ entry.lecturers.join(', ') }}</span>
        </span>
        <span v-if="entry.row.delivery_type" class="inline-flex min-w-0 items-center gap-1.5">
          <Monitor
            v-if="entry.row.delivery_type === 'online'"
            :class="cn('size-4 shrink-0', accent.ink)"
            aria-hidden="true"
          />
          <MapPin v-else :class="cn('size-4 shrink-0', accent.ink)" aria-hidden="true" />
          <span class="truncate">{{
            entry.row.delivery_type === 'online' ? 'Online' : entry.row.venue || 'Vor Ort'
          }}</span>
        </span>
      </span>
      <span
        aria-hidden="true"
        class="grid size-9 shrink-0 place-items-center rounded-full bg-primary/15 text-primary transition-colors duration-200 group-hover:bg-primary group-hover:text-primary-foreground"
      >
        <ArrowUpRight class="size-4" />
      </span>
    </span>
  </Button>
</template>
