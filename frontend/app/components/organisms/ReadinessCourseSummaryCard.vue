<script setup lang="ts">
import ProgressRing from '~/components/atoms/ProgressRing.vue'
import { courseTime } from '~/lib/course-library'
import {
  checkLabels,
  progressLabels,
  type CourseReadiness,
  type ReadinessChange,
} from '~/lib/course-readiness'
import { featureAccent } from '~/lib/feature-accents'
import { portalCardClass } from '~/lib/tones'

defineProps<{
  id: string
  course: CourseReadiness
  link?: string
  copiedSummary: boolean
  onlyOpenChecks: boolean
  visibleChecks: CourseReadiness['checks']
  busy: boolean
  hasWarning: boolean
}>()

const emit = defineEmits<{
  'update:onlyOpenChecks': [value: boolean]
  exportCsv: []
  copySummary: []
  change: [action: ReadinessChange]
}>()

const responsibilities = {
  management: 'Verwaltung',
  company: 'Firma',
  lecturer: 'Lehrkraft',
  assignee: 'Zuständige Person',
} as const

function statusColor(state: string) {
  if (state === 'ready' || state === 'completed') return 'success'
  if (state === 'blocked') return 'error'
  return 'warning'
}

function ringStroke(state: string) {
  if (state === 'ready' || state === 'completed') return 'stroke-success'
  if (state === 'blocked') return 'stroke-danger'
  return 'stroke-calendar-yellow'
}
</script>

<template>
  <UCard
    :class="portalCardClass({ accent: featureAccent(course.id).tone })"
    :ui="{ body: 'grid min-w-0 gap-4' }"
  >
    <header class="space-y-1.5">
      <p class="text-muted">{{ course.organisation_name ?? 'Freier Kurs' }}</p>
      <div class="flex flex-wrap items-center justify-between gap-2">
        <h3 class="font-display text-2xl leading-tight font-bold tracking-tight">{{ course.title }}</h3>
        <UBadge :color="statusColor(course.status)" variant="subtle" class="tabular-nums font-semibold">
          {{ progressLabels[course.status] }} · {{ course.percentage }} %
        </UBadge>
      </div>
      <p v-if="course.starts_at" class="text-muted tabular-nums">
        {{ courseTime(course.starts_at, course.time_zone) }} · {{ course.time_zone }} ·
        {{ course.delivery_type === 'online' ? 'Online' : course.venue }}
      </p>
    </header>
    <div class="flex items-center gap-4">
      <ProgressRing
        size="lg"
        :value="course.percentage"
        label="Vorbereitungsfortschritt"
        :stroke-class="ringStroke(course.status)"
      />
      <p class="font-medium tabular-nums">
        {{ course.completed_count }} von {{ course.applicable_count }} erledigt
      </p>
    </div>
    <p v-if="course.effective_deadline" class="text-muted tabular-nums">
      Vorbereiten bis {{ courseTime(course.effective_deadline, course.time_zone) }}
    </p>
    <nav class="flex flex-wrap gap-2" aria-label="Kursaktionen">
      <UButton
        :to="{ path: '/courses', query: { run: id, view: 'course' } }"
        color="primary"
        variant="solid"
        icon="i-lucide-book-open"
        class="rounded-full"
      >
        Kurs öffnen
      </UButton>
      <UButton
        :to="{ path: '/courses', query: { run: id, view: 'course', section: 'dates' } }"
        color="primary"
        variant="soft"
        icon="i-lucide-calendar-days"
        class="rounded-full"
      >
        Termine prüfen
      </UButton>
      <UButton
        :to="{ path: '/courses', query: { run: id, view: 'course', section: 'materials' } }"
        color="warning"
        variant="soft"
        icon="i-lucide-folder-open"
        class="rounded-full"
      >
        Materialien
      </UButton>
      <UButton
        v-if="link"
        :to="link"
        external
        target="_blank"
        rel="noopener noreferrer"
        color="primary"
        variant="solid"
        icon="i-lucide-external-link"
        class="rounded-full"
      >
        Online-Zugang öffnen
      </UButton>
      <UButton
        type="button"
        color="neutral"
        variant="outline"
        icon="i-lucide-download"
        class="rounded-full"
        @click="emit('exportCsv')"
      >
        Checkliste CSV
      </UButton>
      <UButton
        type="button"
        color="neutral"
        variant="outline"
        :icon="copiedSummary ? 'i-lucide-check' : 'i-lucide-copy'"
        class="rounded-full"
        @click="emit('copySummary')"
      >
        {{ copiedSummary ? 'Kopiert' : 'Zusammenfassung kopieren' }}
      </UButton>
    </nav>
    <div
      v-if="course.checks.some((item) => item.applicable)"
      class="flex items-center justify-end border-t border-hairline/80 pt-3"
    >
      <UCheckbox
        :model-value="onlyOpenChecks"
        label="Nur offene Prüfpunkte"
        class="min-h-8 text-xs"
        @update:model-value="emit('update:onlyOpenChecks', $event === true)"
      />
    </div>
    <div
      v-if="course.checks.some((item) => item.applicable) && !visibleChecks.length"
      class="flex flex-wrap items-center justify-between gap-2 border-t border-hairline/80 pt-3 text-muted"
    >
      <p>Keine offenen Prüfpunkte – alle Anforderungen sind erfüllt.</p>
      <UButton
        v-if="onlyOpenChecks"
        type="button"
        color="neutral"
        variant="ghost"
        size="sm"
        class="min-h-9 rounded-full"
        @click="emit('update:onlyOpenChecks', false)"
      >
        Alle anzeigen
      </UButton>
    </div>
    <div
      v-for="check in visibleChecks"
      :key="check.code"
      class="flex flex-wrap items-center justify-between gap-2 border-t border-hairline/80 pt-3"
    >
      <p>{{ checkLabels[check.code] }} · {{ responsibilities[check.responsible] }}</p>
      <div class="flex flex-wrap items-center gap-2">
        <UButton v-if="check.href" :to="check.href" color="primary" variant="link" size="sm" class="min-h-8">
          Öffnen
        </UButton>
        <UBadge :color="check.complete ? 'success' : check.blocking ? 'error' : 'warning'" variant="subtle">
          {{ check.complete ? 'Erledigt' : check.blocking ? 'Blockiert' : 'Offen' }}
        </UBadge>
        <UButton
          v-if="
            check.code === 'sessions' &&
            !check.complete &&
            course.can_manage &&
            !course.company_preparation &&
            course.staffed &&
            course.starts_at
          "
          color="primary"
          variant="soft"
          size="sm"
          icon="i-lucide-check-circle-2"
          class="min-h-9 rounded-full"
          :disabled="busy || hasWarning"
          @click="emit('change', { kind: 'sessions' })"
        >
          Termine bestätigen
        </UButton>
      </div>
    </div>
    <slot name="settings" />
  </UCard>
</template>
