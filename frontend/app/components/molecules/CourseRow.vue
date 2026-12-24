<script setup lang="ts">
import {
  Archive,
  ArchiveRestore,
  ArrowUpRight,
  CalendarDays,
  Copy,
  Eye,
  EyeOff,
  GraduationCap,
  MapPin,
  Monitor,
  Pencil,
  Trash2,
  UserRound,
} from 'lucide-vue-next'
import { computed, inject, ref, type ShallowRef } from 'vue'
import Badge from '~/components/ui/Badge.vue'
import Button from '~/components/ui/Button.vue'
import Checkbox from '~/components/ui/Checkbox.vue'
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
      <Checkbox
        :model-value="Boolean(selected)"
        :disabled="busy"
        :aria-label="entry.title + ' auswählen'"
        class="min-h-8 min-w-8 justify-center gap-0 rounded-lg bg-card/85 p-1 backdrop-blur-xs"
        @update:model-value="onToggle"
      />
    </div>
    <Button
      variant="ghost"
      class="flex h-auto w-full flex-1 flex-col items-stretch justify-start gap-3 rounded-none p-5 text-left font-normal whitespace-normal hover:bg-transparent"
      :aria-current="active ? 'true' : undefined"
      @click="emit('select', entry.row.id)"
    >
      <span :class="cn('flex items-start justify-between gap-2', selectable && 'pl-9')">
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
    <div v-if="selectable" class="flex flex-wrap items-center gap-1 border-t border-hairline/70 px-4 py-2.5">
      <Button
        variant="ghost"
        size="sm"
        shape="pill"
        class="h-7 px-2 text-xs"
        :disabled="busy"
        :aria-label="'Bearbeiten: ' + entry.title"
        @click.stop="emit('editCourse', entry.row.id)"
      >
        <Pencil class="size-3.5" aria-hidden="true" />
        Bearbeiten
      </Button>
      <Button
        v-if="canTogglePublish"
        variant="ghost"
        size="sm"
        shape="pill"
        class="h-7 px-2 text-xs"
        :disabled="busy"
        :aria-label="(entry.row.published ? 'Verbergen: ' : 'Veröffentlichen: ') + entry.title"
        @click.stop="emit('togglePublish', entry.row.id, !entry.row.published)"
      >
        <EyeOff v-if="entry.row.published" class="size-3.5" aria-hidden="true" />
        <Eye v-else class="size-3.5" aria-hidden="true" />
        {{ entry.row.published ? 'Entwurf' : 'Veröffentlichen' }}
      </Button>
      <Button
        variant="ghost"
        size="sm"
        shape="pill"
        class="h-7 px-2 text-xs"
        :disabled="busy"
        :aria-label="'Duplizieren: ' + entry.title"
        @click.stop="emit('duplicate', entry.row.id)"
      >
        <Copy class="size-3.5" aria-hidden="true" />
        Duplizieren
      </Button>
      <Button
        variant="ghost"
        size="sm"
        shape="pill"
        class="h-7 px-2 text-xs"
        :disabled="busy"
        :aria-label="(entry.row.archived_at ? 'Wiederherstellen: ' : 'Archivieren: ') + entry.title"
        @click.stop="emit('toggleArchive', entry.row.id, !entry.row.archived_at)"
      >
        <ArchiveRestore v-if="entry.row.archived_at" class="size-3.5" aria-hidden="true" />
        <Archive v-else class="size-3.5" aria-hidden="true" />
        {{ entry.row.archived_at ? 'Wiederherstellen' : 'Archivieren' }}
      </Button>
      <Button
        variant="ghost"
        size="sm"
        shape="pill"
        class="h-7 px-2 text-xs text-danger hover:bg-danger/10 hover:text-danger"
        :disabled="busy"
        :aria-label="'Löschen: ' + entry.title"
        @click.stop="emit('deleteCourse', entry.row.id)"
      >
        <Trash2 class="size-3.5" aria-hidden="true" />
        Löschen
      </Button>
    </div>
  </div>
</template>
