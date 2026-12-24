<script setup lang="ts">
import { CalendarDays, CalendarArrowDown, Check, Copy } from 'lucide-vue-next'
import { ref } from 'vue'
import Button from '~/components/ui/Button.vue'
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
        <Button type="button" size="sm" variant="outline" shape="pill" @click="exportSessionsIcs">
          <CalendarArrowDown class="size-3.5" aria-hidden="true" />
          ICS
        </Button>
        <Button type="button" size="sm" variant="ghost" shape="pill" @click="copySessions">
          <Check v-if="copied" class="size-3.5" aria-hidden="true" />
          <Copy v-else class="size-3.5" aria-hidden="true" />
          {{ copied ? 'Kopiert' : 'Kopieren' }}
        </Button>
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
