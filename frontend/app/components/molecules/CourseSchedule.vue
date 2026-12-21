<script setup lang="ts">
import { CalendarDays } from 'lucide-vue-next'
import Button from '~/components/ui/Button.vue'
import { courseTime, type CourseSession } from '~/lib/course-library'
import { runCalendar } from '~/lib/agenda'

defineProps<{ run: string; sessions: CourseSession[]; zone: string | null; visible: boolean }>()
</script>
<template>
  <section class="space-y-2">
    <h3 class="font-semibold">Termine ({{ sessions.length }})</h3>
    <p v-if="!sessions.length" class="text-muted-foreground">Noch keine Termine geplant.</p>
    <template v-else>
      <p class="text-xs text-muted-foreground">{{ zone || 'UTC' }}</p>
      <ol class="max-h-72 divide-y overflow-y-auto tabular-nums">
        <li v-for="slot in sessions" :key="slot.id" class="flex items-center justify-between gap-2 py-2">
          <div>
            <time :datetime="slot.starts_at">{{ courseTime(slot.starts_at, zone) }}</time>
            <time :datetime="slot.ends_at" class="block text-xs text-muted-foreground"
              >bis {{ courseTime(slot.ends_at, zone) }}</time
            >
          </div>
          <Button v-if="visible" as-child size="icon" variant="ghost">
            <NuxtLink
              :to="runCalendar(run, slot.starts_at)"
              :aria-label="'Im Kalender anzeigen · ' + courseTime(slot.starts_at, zone)"
              title="Im Kalender anzeigen"
            >
              <CalendarDays aria-hidden="true" />
            </NuxtLink>
          </Button>
        </li>
      </ol>
    </template>
  </section>
</template>
