<script setup lang="ts">
import { ArrowUpRight, CalendarDays, GraduationCap, MapPin, Monitor } from 'lucide-vue-next'
import { computed } from 'vue'
import Badge from '~/components/ui/Badge.vue'
import Button from '~/components/ui/Button.vue'
import { courseStatus, courseTime, type CourseEntry } from '~/lib/course-library'
import { accentCardClass, featureAccent } from '~/lib/feature-accents'
import { cn } from '~/lib/utils'

const props = defineProps<{ entry: CourseEntry; active: boolean }>()
defineEmits<{ select: [id: string] }>()
const accent = computed(() => featureAccent(props.entry.row.id))
</script>

<template>
  <Button
    variant="ghost"
    :class="
      cn(
        'group flex h-full w-full flex-col items-stretch justify-start gap-3 rounded-2xl border border-hairline/90 p-5 text-left font-normal whitespace-normal shadow-xs transition-all duration-200 hover:-translate-y-0.5 hover:bg-transparent hover:shadow-md',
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
      <Badge
        :variant="entry.row.archived_at ? 'outline' : entry.row.published ? 'success' : 'secondary'"
        class="rounded-full px-2.5 font-semibold"
      >
        {{ courseStatus(entry.row) }}
      </Badge>
    </span>
    <span class="grid min-w-0 gap-1">
      <span
        class="font-display text-base leading-snug font-bold tracking-tight wrap-anywhere text-foreground"
        >{{ entry.title }}</span
      >
      <span v-if="entry.row.organisations" class="text-sm text-muted-foreground wrap-anywhere">
        {{ entry.row.organisations.name }}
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
