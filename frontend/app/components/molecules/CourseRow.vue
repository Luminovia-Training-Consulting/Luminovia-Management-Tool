<script setup lang="ts">
import type { DropdownMenuItem } from '@nuxt/ui'
import { computed, inject, ref, type ShallowRef } from 'vue'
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
const props = defineProps<{
  entry: CourseEntry
  active: boolean
  selectable?: boolean
  canArchive?: boolean
  selected?: boolean
  busy?: boolean
}>()
const emit = defineEmits<{
  select: [id: string]
  toggleSelect: [id: string, shiftKey: boolean]
  duplicate: [id: string]
  togglePublish: [id: string, publish: boolean]
  toggleArchive: [id: string, archive: boolean]
  editCourse: [id: string]
  deleteCourse: [id: string]
}>()
const shiftPressed = ref(false)
const canTogglePublish = computed(
  () =>
    Boolean(props.selectable) &&
    !props.entry.row.archived_at &&
    Boolean(props.entry.row.template_id) &&
    !props.entry.row.jobs.length,
)
const readinessMap = inject<ShallowRef<ReadonlyMap<string, CourseRowReadiness>> | undefined>(
  readinessKey,
  undefined,
)
const accent = computed(() => featureAccent(props.entry.row.id))
const offer = computed(() => courseOfferBadge(props.entry.row))
const offerBadgeColor = computed<'success' | 'warning' | 'neutral'>(() => {
  if (offer.value.variant === 'success') return 'success'
  if (offer.value.variant === 'warning') return 'warning'
  return 'neutral'
})
const offerBadgeVariant = computed<'subtle' | 'outline'>(() =>
  offer.value.variant === 'outline' ? 'outline' : 'subtle',
)
const showStatus = computed(() => showCourseStatusBadge(props.entry.row, offer.value))
const readinessBadge = computed(() => {
  const item = readinessMap?.value.get(props.entry.row.id)
  if (!item) return undefined
  const detail = `Vorbereitung: ${item.completed_count} von ${item.applicable_count} (${item.percentage}%)`
  if (item.status === 'blocked') return { label: 'Blockiert', color: 'error' as const, detail }
  if (item.completed_count >= item.applicable_count || item.percentage >= 100) {
    return { label: 'Bereit', color: 'success' as const, detail }
  }
  return { label: 'Offen', color: 'warning' as const, detail }
})
const actionItems = computed<DropdownMenuItem[][]>(() => [
  [
    {
      label: 'Bearbeiten',
      icon: 'i-lucide-pencil',
      disabled: props.busy,
      onSelect: () => emit('editCourse', props.entry.row.id),
    },
    ...(canTogglePublish.value
      ? [
          {
            label: props.entry.row.published ? 'Auf Entwurf setzen' : 'Veröffentlichen',
            icon: props.entry.row.published ? 'i-lucide-eye-off' : 'i-lucide-eye',
            disabled: props.busy,
            onSelect: () => emit('togglePublish', props.entry.row.id, !props.entry.row.published),
          } satisfies DropdownMenuItem,
        ]
      : []),
    {
      label: 'Duplizieren',
      icon: 'i-lucide-copy',
      disabled: props.busy,
      onSelect: () => emit('duplicate', props.entry.row.id),
    },
  ],
  [
    ...(props.canArchive
      ? [
          {
            label: props.entry.row.archived_at ? 'Wiederherstellen' : 'Archivieren',
            icon: props.entry.row.archived_at ? 'i-lucide-archive-restore' : 'i-lucide-archive',
            disabled: props.busy,
            onSelect: () => emit('toggleArchive', props.entry.row.id, !props.entry.row.archived_at),
          } satisfies DropdownMenuItem,
        ]
      : []),
    {
      label: 'Löschen',
      icon: 'i-lucide-trash-2',
      color: 'error',
      disabled: props.busy,
      onSelect: () => emit('deleteCourse', props.entry.row.id),
    },
  ],
])
function onToggle() {
  const withShift = shiftPressed.value
  shiftPressed.value = false
  emit('toggleSelect', props.entry.row.id, withShift)
}
</script>

<template>
  <div
    :class="
      cn(
        'list-row-virtual group relative flex h-full min-w-0 flex-col overflow-hidden rounded-2xl border border-hairline/90 shadow-xs transition-all duration-200 hover:-translate-y-0.5 hover:shadow-md motion-reduce:hover:translate-y-0',
        accentCardClass(accent),
        (active || selected) && 'ring-2 ring-primary/45',
      )
    "
  >
    <div
      v-if="selectable"
      class="absolute top-3.5 left-3.5 z-10"
      @pointerdown.capture="shiftPressed = $event.shiftKey"
      @click.stop
    >
      <UCheckbox
        :model-value="Boolean(selected)"
        :disabled="busy"
        :aria-label="entry.title + ' auswählen'"
        class="min-h-11 min-w-11 justify-center rounded-lg bg-default/85 p-1 backdrop-blur-xs lg:min-h-8 lg:min-w-8"
        @update:model-value="onToggle"
      />
    </div>
    <div v-if="selectable" class="absolute top-3 right-3 z-10" @click.stop>
      <UDropdownMenu :items="actionItems" :content="{ align: 'end' }">
        <UButton
          type="button"
          color="neutral"
          variant="ghost"
          size="xs"
          square
          icon="i-lucide-ellipsis"
          class="size-11 min-h-11 justify-center rounded-full bg-default/85 backdrop-blur-xs hover:bg-default lg:size-8 lg:min-h-8"
          :disabled="busy"
          :aria-label="'Aktionen für ' + entry.title"
        />
      </UDropdownMenu>
    </div>
    <UButton
      color="neutral"
      variant="ghost"
      class="flex h-auto w-full flex-1 flex-col items-stretch justify-start gap-3 rounded-none p-5 text-left font-normal whitespace-normal hover:bg-transparent"
      :aria-current="active ? 'true' : undefined"
      @click="emit('select', entry.row.id)"
    >
      <span
        :class="cn('flex items-start justify-between gap-2', selectable && 'pr-11 pl-11 lg:pr-9 lg:pl-9')"
      >
        <span :class="cn('grid size-10 shrink-0 place-items-center rounded-xl', accent.chip)">
          <UIcon name="i-lucide-graduation-cap" class="size-5" aria-hidden="true" />
        </span>
        <span class="flex flex-wrap justify-end gap-1.5">
          <UBadge
            :color="offerBadgeColor"
            :variant="offerBadgeVariant"
            class="rounded-full px-2.5 font-semibold"
            >{{ offer.label }}</UBadge
          >
          <UBadge
            v-if="showStatus"
            :color="entry.row.archived_at ? 'neutral' : entry.row.published ? 'success' : 'neutral'"
            :variant="entry.row.archived_at ? 'outline' : 'subtle'"
            class="rounded-full px-2.5 font-semibold"
          >
            {{ courseStatus(entry.row) }}
          </UBadge>
          <UBadge
            v-if="readinessBadge"
            :color="readinessBadge.color"
            variant="subtle"
            :title="readinessBadge.detail"
            class="rounded-full px-2.5 font-semibold"
          >
            {{ readinessBadge.label }}
          </UBadge>
        </span>
      </span>
      <span class="grid min-w-0 gap-1">
        <span
          class="font-display text-base leading-snug font-bold tracking-tight wrap-anywhere text-foreground"
          >{{ entry.title }}</span
        >
        <span v-if="entry.row.organisations" class="text-sm text-muted wrap-anywhere">
          {{ entry.row.organisations.name }}
        </span>
        <span v-if="entry.row.course_template_summary?.description" class="line-clamp-2 text-xs text-muted">
          {{ entry.row.course_template_summary.description }}
        </span>
      </span>
      <span class="mt-auto flex items-end justify-between gap-3 border-t border-hairline pt-3">
        <span class="grid min-w-0 gap-1 text-xs text-muted">
          <span class="inline-flex items-center gap-1.5">
            <UIcon
              name="i-lucide-calendar-days"
              :class="cn('size-4 shrink-0', accent.ink)"
              aria-hidden="true"
            />
            {{
              entry.row.course_sessions[0]
                ? courseTime(entry.row.course_sessions[0].starts_at, entry.row.time_zone)
                : 'Termin offen'
            }}
          </span>
          <span v-if="entry.lecturers.length" class="inline-flex min-w-0 items-center gap-1.5">
            <UIcon name="i-lucide-user-round" :class="cn('size-4 shrink-0', accent.ink)" aria-hidden="true" />
            <span class="truncate">{{ entry.lecturers.join(', ') }}</span>
          </span>
          <span v-if="entry.row.delivery_type" class="inline-flex min-w-0 items-center gap-1.5">
            <UIcon
              v-if="entry.row.delivery_type === 'online'"
              name="i-lucide-monitor"
              :class="cn('size-4 shrink-0', accent.ink)"
              aria-hidden="true"
            />
            <UIcon
              v-else
              name="i-lucide-map-pin"
              :class="cn('size-4 shrink-0', accent.ink)"
              aria-hidden="true"
            />
            <span class="truncate">{{
              entry.row.delivery_type === 'online' ? 'Online' : entry.row.venue || 'Vor Ort'
            }}</span>
          </span>
        </span>
        <span
          aria-hidden="true"
          class="grid size-9 shrink-0 place-items-center rounded-full bg-primary/15 text-primary transition-colors duration-200 group-hover:bg-primary group-hover:text-primary-foreground"
        >
          <UIcon name="i-lucide-arrow-up-right" class="size-4" />
        </span>
      </span>
    </UButton>
  </div>
</template>
