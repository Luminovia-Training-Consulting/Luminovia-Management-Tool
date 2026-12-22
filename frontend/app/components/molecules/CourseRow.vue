<script setup lang="ts">
import { CalendarDays, ChevronRight, MapPin, Monitor } from 'lucide-vue-next'
import Badge from '~/components/ui/Badge.vue'
import Button from '~/components/ui/Button.vue'
import { courseStatus, courseTime, type CourseEntry } from '~/lib/course-library'

defineProps<{ entry: CourseEntry; active: boolean }>()
defineEmits<{ select: [id: string] }>()
</script>

<template>
  <Button
    variant="ghost"
    class="group relative flex h-auto w-full justify-start gap-3 rounded-none p-4 text-left whitespace-normal transition-colors duration-150 hover:bg-surface-muted/60"
    :class="{ 'bg-accent/70 text-foreground hover:bg-accent/80': active }"
    :aria-current="active ? 'true' : undefined"
    @click="$emit('select', entry.row.id)"
  >
    <span v-if="active" aria-hidden="true" class="absolute inset-y-2 start-0 w-1 rounded-full bg-primary" />
    <span class="min-w-0 flex-1 space-y-2">
      <span class="flex flex-wrap items-center gap-2">
        <span class="font-semibold wrap-anywhere">{{ entry.title }}</span>
        <Badge :variant="entry.row.archived_at ? 'outline' : entry.row.published ? 'success' : 'secondary'">
          {{ courseStatus(entry.row) }}
        </Badge>
      </span>
      <span v-if="entry.row.organisations" class="block text-sm font-normal wrap-anywhere">
        {{ entry.row.organisations.name }}
      </span>
      <span class="flex flex-wrap gap-x-4 gap-y-1 text-xs font-normal text-muted-foreground">
        <span class="inline-flex items-center gap-1.5">
          <CalendarDays aria-hidden="true" />
          {{
            entry.row.course_sessions[0]
              ? courseTime(entry.row.course_sessions[0].starts_at, entry.row.time_zone)
              : 'Termin offen'
          }}
        </span>
        <span v-if="entry.row.delivery_type" class="inline-flex min-w-0 items-center gap-1.5">
          <Monitor v-if="entry.row.delivery_type === 'online'" aria-hidden="true" />
          <MapPin v-else aria-hidden="true" />
          <span class="truncate">{{
            entry.row.delivery_type === 'online' ? 'Online' : entry.row.venue || 'Vor Ort'
          }}</span>
        </span>
      </span>
    </span>
    <ChevronRight
      class="shrink-0 text-muted-foreground transition-transform duration-150 group-hover:translate-x-0.5 group-hover:text-foreground"
      aria-hidden="true"
    />
  </Button>
</template>
