<script setup lang="ts">
import { computed, ref } from 'vue'
import type { LearningAnalyticsReport } from '~/lib/finance-report-schema'
import Button from '~/components/ui/Button.vue'
import Card from '~/components/ui/Card.vue'
import Select from '~/components/ui/Select.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'

const props = defineProps<{
  report: LearningAnalyticsReport
  page: number
  academy?: boolean
}>()

const emit = defineEmits<{ page: [next: number] }>()

type CourseSort = 'default' | 'title' | 'enrolments' | 'completion' | 'attendance'
const sortBy = ref<CourseSort>('default')

const statusLabels = {
  all: 'Alle Kurse',
  draft: 'Entwurf',
  running: 'Laufend',
  upcoming: 'Anstehend',
  finished: 'Abgeschlossen',
  archived: 'Archiviert',
}

function completionRate(completions: number, enrolments: number): number {
  if (!enrolments) return 0
  return Math.min(100, Math.round((completions / enrolments) * 100))
}

function attendanceRate(present: number, excused: number, absent: number): number {
  const total = present + excused + absent
  if (!total) return 0
  return Math.min(100, Math.round((present / total) * 100))
}

const totalCompletionPct = computed(() =>
  completionRate(props.report.totals.completions, props.report.totals.enrolments),
)
const totalAttendancePct = computed(() =>
  attendanceRate(props.report.totals.present, props.report.totals.excused, props.report.totals.absent),
)

const sortedCourses = computed(() => {
  const list = [...props.report.courses]
  if (sortBy.value === 'title') list.sort((a, b) => a.title.localeCompare(b.title, 'de'))
  else if (sortBy.value === 'enrolments') list.sort((a, b) => b.enrolments - a.enrolments)
  else if (sortBy.value === 'completion')
    list.sort(
      (a, b) => completionRate(b.completions, b.enrolments) - completionRate(a.completions, a.enrolments),
    )
  else if (sortBy.value === 'attendance')
    list.sort(
      (a, b) =>
        attendanceRate(b.present, b.excused, b.absent) - attendanceRate(a.present, a.excused, a.absent),
    )
  return list
})
</script>
<template>
  <div class="grid gap-3 sm:grid-cols-2 lg:grid-cols-4" aria-label="Lernanalyse-Kennzahlen">
    <Card accent="blue" class="grid gap-1 rounded-2xl p-4">
      <span class="text-xs font-medium text-muted-foreground">Kurse</span>
      <span class="font-display text-2xl font-bold tabular-nums">{{ report.totals.courses }}</span>
      <span class="text-xs text-muted-foreground tabular-nums">{{ report.totals.upcoming }} anstehend</span>
    </Card>
    <Card accent="mint" class="grid gap-1 rounded-2xl p-4">
      <span class="text-xs font-medium text-muted-foreground">Teilnehmende</span>
      <span class="font-display text-2xl font-bold tabular-nums">{{ report.totals.participants }}</span>
      <span class="text-xs text-muted-foreground tabular-nums">
        {{ report.totals.certificates }} Zertifikate
      </span>
    </Card>
    <Card accent="lilac" class="grid gap-1.5 rounded-2xl p-4">
      <span class="text-xs font-medium text-muted-foreground">Abschlussquote</span>
      <span class="font-display text-2xl font-bold tabular-nums">{{ totalCompletionPct }} %</span>
      <progress
        :value="totalCompletionPct"
        max="100"
        aria-label="Abschlussquote gesamt"
        class="h-2 w-full overflow-hidden rounded-full bg-surface-muted [&::-moz-progress-bar]:rounded-full [&::-moz-progress-bar]:bg-primary [&::-webkit-progress-bar]:rounded-full [&::-webkit-progress-bar]:bg-surface-muted [&::-webkit-progress-value]:rounded-full [&::-webkit-progress-value]:bg-primary"
      />
    </Card>
    <Card accent="peach" class="grid gap-1.5 rounded-2xl p-4">
      <span class="text-xs font-medium text-muted-foreground">Anwesenheitsquote</span>
      <span class="font-display text-2xl font-bold tabular-nums">{{ totalAttendancePct }} %</span>
      <progress
        :value="totalAttendancePct"
        max="100"
        aria-label="Anwesenheitsquote gesamt"
        class="h-2 w-full overflow-hidden rounded-full bg-surface-muted [&::-moz-progress-bar]:rounded-full [&::-moz-progress-bar]:bg-tone [&::-webkit-progress-bar]:rounded-full [&::-webkit-progress-bar]:bg-surface-muted [&::-webkit-progress-value]:rounded-full [&::-webkit-progress-value]:bg-tone"
      />
    </Card>
  </div>
  <div class="flex flex-wrap items-center justify-between gap-2">
    <p class="text-sm text-muted-foreground tabular-nums">
      {{ report.time_zone }} · {{ report.totals.completions }} Abschlüsse ·
      {{ report.totals.certificates }} Zertifikate
    </p>
    <Select
      v-if="report.courses.length > 1"
      v-model="sortBy"
      aria-label="Kursergebnisse sortieren"
      class="w-auto min-w-44"
    >
      <option value="default">Standardreihenfolge</option>
      <option value="title">Titel (A–Z)</option>
      <option value="enrolments">Anmeldungen (absteigend)</option>
      <option value="completion">Abschlussquote (%)</option>
      <option value="attendance">Anwesenheitsquote (%)</option>
    </Select>
  </div>
  <AsyncState v-if="!report.courses.length" state="empty" />
  <Card
    v-for="course in sortedCourses"
    :key="course.id"
    accent="pink"
    class="grid gap-2.5 rounded-2xl wrap-anywhere"
  >
    <div class="flex flex-wrap items-start justify-between gap-2">
      <div class="min-w-0 space-y-0.5">
        <p class="text-sm text-muted-foreground">
          {{ course.organisation }} · {{ statusLabels[course.status] }}
        </p>
        <h3 class="font-display font-semibold tracking-tight">
          <NuxtLink
            :to="{ path: academy ? '/lms' : '/courses', query: { run: course.id } }"
            class="hover:text-primary hover:underline"
          >
            {{ course.title }}
          </NuxtLink>
        </h3>
      </div>
      <div class="flex flex-wrap gap-1.5">
        <Button v-if="!academy" as-child variant="outline" size="sm" shape="pill">
          <NuxtLink :to="{ path: '/courses', query: { run: course.id } }">Kurs</NuxtLink>
        </Button>
        <Button as-child variant="tinted" size="sm" shape="pill">
          <NuxtLink :to="{ path: '/lms', query: { run: course.id } }">LMS</NuxtLink>
        </Button>
      </div>
    </div>
    <p class="text-sm tabular-nums">
      {{ course.enrolments }} Anmeldungen · {{ course.completions }} Abschlüsse ·
      {{ course.certificates }} Zertifikate
    </p>
    <div class="grid gap-2 sm:grid-cols-2">
      <div class="grid gap-1 text-xs">
        <div class="flex items-center justify-between text-muted-foreground">
          <span>Abschlüsse</span>
          <span class="tabular-nums">{{ completionRate(course.completions, course.enrolments) }} %</span>
        </div>
        <progress
          :value="completionRate(course.completions, course.enrolments)"
          max="100"
          :aria-label="'Abschlussquote ' + course.title"
          class="h-1.5 w-full overflow-hidden rounded-full bg-surface-muted [&::-moz-progress-bar]:rounded-full [&::-moz-progress-bar]:bg-primary [&::-webkit-progress-bar]:rounded-full [&::-webkit-progress-bar]:bg-surface-muted [&::-webkit-progress-value]:rounded-full [&::-webkit-progress-value]:bg-primary"
        />
      </div>
      <div class="grid gap-1 text-xs">
        <div class="flex items-center justify-between text-muted-foreground">
          <span>Anwesenheit</span>
          <span class="tabular-nums">
            {{ attendanceRate(course.present, course.excused, course.absent) }} %
          </span>
        </div>
        <progress
          :value="attendanceRate(course.present, course.excused, course.absent)"
          max="100"
          :aria-label="'Anwesenheitsquote ' + course.title"
          class="h-1.5 w-full overflow-hidden rounded-full bg-surface-muted [&::-moz-progress-bar]:rounded-full [&::-moz-progress-bar]:bg-tone [&::-webkit-progress-bar]:rounded-full [&::-webkit-progress-bar]:bg-surface-muted [&::-webkit-progress-value]:rounded-full [&::-webkit-progress-value]:bg-tone"
        />
      </div>
    </div>
    <p class="text-xs text-muted-foreground tabular-nums">
      {{ course.sessions }} Termine · {{ course.minutes }} Minuten · {{ course.present }} anwesend ·
      {{ course.excused }} entschuldigt · {{ course.absent }} abwesend
    </p>
  </Card>
  <div v-if="page > 1 || page * 25 < report.totals.courses" class="flex flex-wrap items-center gap-3">
    <Button variant="tinted" shape="pill" :disabled="page === 1" @click="emit('page', page - 1)"
      >Zurück</Button
    >
    <span class="text-sm text-muted-foreground tabular-nums">Seite {{ page }}</span>
    <Button
      variant="tinted"
      shape="pill"
      :disabled="page * 25 >= report.totals.courses"
      @click="emit('page', page + 1)"
      >Weiter</Button
    >
  </div>
</template>
