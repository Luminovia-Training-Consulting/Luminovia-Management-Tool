<script setup lang="ts">
import { computed, ref } from 'vue'
import type { LearningAnalyticsReport } from '~/lib/finance-report-schema'
import { portalCardClass } from '~/lib/tones'
import AsyncState from '~/components/molecules/AsyncState.vue'

const props = defineProps<{
  report: LearningAnalyticsReport
  page: number
  academy?: boolean
}>()

const emit = defineEmits<{ page: [next: number] }>()

type CourseSort = 'default' | 'title' | 'enrolments' | 'completion' | 'attendance'
const sortBy = ref<CourseSort>('default')

const sortItems: { label: string; value: CourseSort }[] = [
  { label: 'Standardreihenfolge', value: 'default' },
  { label: 'Titel (A–Z)', value: 'title' },
  { label: 'Anmeldungen (absteigend)', value: 'enrolments' },
  { label: 'Abschlussquote (%)', value: 'completion' },
  { label: 'Anwesenheitsquote (%)', value: 'attendance' },
]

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
    <UCard :class="portalCardClass({ accent: 'blue' })" :ui="{ body: 'grid gap-1 p-4' }">
      <span class="text-xs font-medium text-muted">Kurse</span>
      <span class="font-display text-2xl font-bold tabular-nums">{{ report.totals.courses }}</span>
      <span class="text-xs text-muted tabular-nums">{{ report.totals.upcoming }} anstehend</span>
    </UCard>
    <UCard :class="portalCardClass({ accent: 'mint' })" :ui="{ body: 'grid gap-1 p-4' }">
      <span class="text-xs font-medium text-muted">Teilnehmende</span>
      <span class="font-display text-2xl font-bold tabular-nums">{{ report.totals.participants }}</span>
      <span class="text-xs text-muted tabular-nums"> {{ report.totals.certificates }} Zertifikate </span>
    </UCard>
    <UCard :class="portalCardClass({ accent: 'lilac' })" :ui="{ body: 'grid gap-1.5 p-4' }">
      <span class="text-xs font-medium text-muted">Abschlussquote</span>
      <span class="font-display text-2xl font-bold tabular-nums">{{ totalCompletionPct }} %</span>
      <UProgress
        :model-value="totalCompletionPct"
        :max="100"
        size="sm"
        color="primary"
        aria-label="Abschlussquote gesamt"
        :get-value-label="(value) => `Abschlussquote gesamt: ${value ?? 0} %`"
        :ui="{ base: 'bg-surface-muted' }"
      />
    </UCard>
    <UCard :class="portalCardClass({ accent: 'peach' })" :ui="{ body: 'grid gap-1.5 p-4' }">
      <span class="text-xs font-medium text-muted">Anwesenheitsquote</span>
      <span class="font-display text-2xl font-bold tabular-nums">{{ totalAttendancePct }} %</span>
      <UProgress
        :model-value="totalAttendancePct"
        :max="100"
        size="sm"
        aria-label="Anwesenheitsquote gesamt"
        :get-value-label="(value) => `Anwesenheitsquote gesamt: ${value ?? 0} %`"
        :ui="{ base: 'bg-surface-muted', indicator: 'bg-tone' }"
      />
    </UCard>
  </div>
  <div class="flex flex-wrap items-center justify-between gap-2">
    <p class="text-sm text-muted tabular-nums">
      {{ report.time_zone }} · {{ report.totals.completions }} Abschlüsse ·
      {{ report.totals.certificates }} Zertifikate
    </p>
    <USelect
      v-if="report.courses.length > 1"
      v-model="sortBy"
      :items="sortItems"
      value-key="value"
      label-key="label"
      aria-label="Kursergebnisse sortieren"
      class="w-auto min-w-44"
    />
  </div>
  <AsyncState v-if="!report.courses.length" state="empty" />
  <UCard
    v-for="course in sortedCourses"
    :key="course.id"
    :class="portalCardClass({ accent: 'pink' })"
    :ui="{ body: 'grid gap-2.5 wrap-anywhere' }"
  >
    <div class="flex flex-wrap items-start justify-between gap-2">
      <div class="min-w-0 space-y-0.5">
        <p class="text-sm text-muted">{{ course.organisation }} · {{ statusLabels[course.status] }}</p>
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
        <UButton
          v-if="!academy"
          :to="{ path: '/courses', query: { run: course.id } }"
          color="neutral"
          variant="outline"
          size="sm"
          class="rounded-full"
        >
          Kurs
        </UButton>
        <UButton
          :to="{ path: '/lms', query: { run: course.id } }"
          color="primary"
          variant="soft"
          size="sm"
          class="rounded-full"
        >
          LMS
        </UButton>
      </div>
    </div>
    <p class="text-sm tabular-nums">
      {{ course.enrolments }} Anmeldungen · {{ course.completions }} Abschlüsse ·
      {{ course.certificates }} Zertifikate
    </p>
    <div class="grid gap-2 sm:grid-cols-2">
      <div class="grid gap-1 text-xs">
        <div class="flex items-center justify-between text-muted">
          <span>Abschlüsse</span>
          <span class="tabular-nums">{{ completionRate(course.completions, course.enrolments) }} %</span>
        </div>
        <UProgress
          :model-value="completionRate(course.completions, course.enrolments)"
          :max="100"
          size="xs"
          color="primary"
          :aria-label="'Abschlussquote ' + course.title"
          :get-value-label="(value) => `Abschlussquote ${course.title}: ${value ?? 0} %`"
          :ui="{ base: 'bg-surface-muted' }"
        />
      </div>
      <div class="grid gap-1 text-xs">
        <div class="flex items-center justify-between text-muted">
          <span>Anwesenheit</span>
          <span class="tabular-nums">
            {{ attendanceRate(course.present, course.excused, course.absent) }} %
          </span>
        </div>
        <UProgress
          :model-value="attendanceRate(course.present, course.excused, course.absent)"
          :max="100"
          size="xs"
          :aria-label="'Anwesenheitsquote ' + course.title"
          :get-value-label="(value) => `Anwesenheitsquote ${course.title}: ${value ?? 0} %`"
          :ui="{ base: 'bg-surface-muted', indicator: 'bg-tone' }"
        />
      </div>
    </div>
    <p class="text-xs text-muted tabular-nums">
      {{ course.sessions }} Termine · {{ course.minutes }} Minuten · {{ course.present }} anwesend ·
      {{ course.excused }} entschuldigt · {{ course.absent }} abwesend
    </p>
  </UCard>
  <div v-if="page > 1 || page * 25 < report.totals.courses" class="flex flex-wrap items-center gap-3">
    <UButton
      color="primary"
      variant="soft"
      class="rounded-full"
      :disabled="page === 1"
      @click="emit('page', page - 1)"
      >Zurück</UButton
    >
    <span class="text-sm text-muted tabular-nums">Seite {{ page }}</span>
    <UButton
      color="primary"
      variant="soft"
      class="rounded-full"
      :disabled="page * 25 >= report.totals.courses"
      @click="emit('page', page + 1)"
      >Weiter</UButton
    >
  </div>
</template>
