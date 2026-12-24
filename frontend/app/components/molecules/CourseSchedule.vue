<script setup lang="ts">
import { ref } from 'vue'
import { dateTimeRange } from '../../../shared/courses/dates'
import { courseTime, type CourseSession } from '~/lib/course-library'
import { downloadCourseIcs } from '~/lib/ics-export'
import { runCalendar } from '~/lib/agenda'

const props = defineProps<{ run: string; sessions: CourseSession[]; zone: string | null; visible: boolean }>()
const copied = ref(false)

function exportSessionsIcs() {
  if (!props.sessions.length) return
  downloadCourseIcs(
    {
      prodId: '-//Luminovia//Portal Schedule//DE',
      calendarName: 'Kurstermine',
      events: props.sessions.map((slot) => ({
        uid: `course.${props.run}.${slot.id}@luminovia.org`,
        startsAt: slot.starts_at,
        endsAt: slot.ends_at,
        summary: 'Kurstermin',
        timeZone: props.zone,
      })),
    },
    `luminovia-termine-${props.run.slice(0, 8)}.ics`,
  )
}

async function copySessions() {
  if (!props.sessions.length) return
  const zone = props.zone || 'UTC'
  const lines = [
    `Kurstermine (${zone})`,
    ...props.sessions.map((slot) => `- ${dateTimeRange(slot.starts_at, slot.ends_at, 'de-DE', zone)}`),
  ]
  try {
    await navigator.clipboard.writeText(lines.join('\n'))
    copied.value = true
    setTimeout(() => {
      copied.value = false
    }, 2000)
  } catch {
    copied.value = false
  }
}
</script>
<template>
  <section class="space-y-2">
    <div class="flex flex-wrap items-center justify-between gap-2">
      <h3 class="font-semibold">Termine ({{ sessions.length }})</h3>
      <div v-if="sessions.length" class="flex flex-wrap gap-1.5">
        <UButton
          type="button"
          size="sm"
          color="neutral"
          variant="outline"
          icon="i-lucide-calendar-arrow-down"
          class="rounded-full"
          @click="exportSessionsIcs"
        >
          ICS
        </UButton>
        <UButton
          type="button"
          size="sm"
          color="neutral"
          variant="ghost"
          :icon="copied ? 'i-lucide-check' : 'i-lucide-copy'"
          class="rounded-full"
          @click="copySessions"
        >
          {{ copied ? 'Kopiert' : 'Kopieren' }}
        </UButton>
      </div>
    </div>
    <p v-if="!sessions.length" class="text-muted-foreground">Noch keine Termine geplant.</p>
    <template v-else>
      <p class="text-xs text-muted-foreground">{{ zone || 'UTC' }}</p>
      <ol class="max-h-72 divide-y overflow-y-auto tabular-nums">
        <li v-for="slot in sessions" :key="slot.id" class="flex items-center justify-between gap-2 py-2">
          <time :datetime="slot.starts_at">{{
            dateTimeRange(slot.starts_at, slot.ends_at, 'de-DE', zone || 'UTC')
          }}</time>
          <UButton
            v-if="visible"
            :to="runCalendar(run, slot.starts_at)"
            size="sm"
            square
            color="neutral"
            variant="ghost"
            icon="i-lucide-calendar-days"
            class="justify-center"
            :aria-label="'Im Kalender anzeigen · ' + courseTime(slot.starts_at, zone)"
            title="Im Kalender anzeigen"
          />
        </li>
      </ol>
    </template>
  </section>
</template>
