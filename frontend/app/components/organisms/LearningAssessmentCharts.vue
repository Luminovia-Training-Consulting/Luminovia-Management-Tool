<script setup lang="ts">
import { computed, ref } from 'vue'
import FinanceBarChart from '~/components/atoms/FinanceBarChart.vue'
import FinanceDonut from '~/components/atoms/FinanceDonut.vue'
import FinanceKpi from '~/components/atoms/FinanceKpi.vue'
import FinanceLineChart from '~/components/atoms/FinanceLineChart.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import type { AppLocale } from '~/lib/i18n'
import {
  buildLearningChartsViewModel,
  LEARNING_TABLE_UI,
  type AnalyticsScope,
  type LearningAnalyticsReport,
} from '~/lib/learning-analytics'
import { portalCardClass } from '~/lib/tones'

const props = defineProps<{
  report: LearningAnalyticsReport
  scope: AnalyticsScope
  page: number
  locale: AppLocale
  exporting?: boolean
  exportError?: string
}>()
const emit = defineEmits<{ 'update:page': [next: number]; exportCsv: []; exportJson: [] }>()
const showCourseTable = ref(false)
const showParticipationTable = ref(false)
const t = (de: string, en: string) => (props.locale === 'en' ? en : de)
const vm = computed(() => buildLearningChartsViewModel(props.report, props.locale))
</script>

<template>
  <AsyncState
    v-if="!report.totals.courses"
    state="empty"
    :message="t('Für diese Auswahl wurden keine Kurse gefunden.', 'No courses match this selection.')"
  />
  <div v-else class="grid min-w-0 gap-5">
    <section
      :aria-label="t('Kennzahlen zur gesamten Auswahl', 'Metrics for the full selection')"
      class="grid gap-3 sm:grid-cols-2 lg:grid-cols-3 xl:grid-cols-5"
    >
      <FinanceKpi
        v-for="item in vm.kpis"
        :key="item.label"
        :label="item.label"
        :value="item.value"
        :hint="item.hint"
        :tone="item.tone"
      />
    </section>

    <UCard :class="portalCardClass({ accent: 'blue' })" :ui="{ body: 'grid gap-3' }">
      <div class="flex flex-wrap items-center justify-between gap-2">
        <div>
          <h2 class="font-display text-lg font-semibold">
            {{ t('Kennzahlen je Kurs', 'Metrics by course') }}
          </h2>
          <p class="text-xs text-muted tabular-nums">
            {{
              t(
                `Kurse auf dieser Seite: ${vm.fmtCount(report.courses.length)} von ${vm.fmtCount(report.totals.courses)}`,
                `Courses on this page: ${vm.fmtCount(report.courses.length)} of ${vm.fmtCount(report.totals.courses)}`,
              )
            }}
          </p>
        </div>
        <div v-if="report.courses.length" class="flex flex-wrap gap-2">
          <UButton
            color="neutral"
            variant="outline"
            size="sm"
            icon="i-lucide-download"
            class="rounded-full"
            :loading="exporting"
            @click="emit('exportCsv')"
            >CSV</UButton
          >
          <UButton
            color="neutral"
            variant="outline"
            size="sm"
            icon="i-lucide-download"
            class="rounded-full"
            :loading="exporting"
            @click="emit('exportJson')"
            >JSON</UButton
          >
        </div>
      </div>
      <UAlert v-if="exportError" color="error" variant="soft" role="alert" :title="exportError" />
      <UTable
        :data="report.courses"
        :columns="vm.courseColumns"
        :get-row-id="(r) => r.id"
        :caption="t('Kennzahlen je Kurs', 'Metrics by course')"
        :ui="LEARNING_TABLE_UI"
      >
        <template #title-cell="{ row }">
          <NuxtLink
            v-if="row.original.status !== 'archived'"
            :to="{ path: '/courses', query: { run: row.original.id } }"
            class="font-medium text-primary hover:underline"
            >{{ row.original.title }}</NuxtLink
          >
          <span v-else class="font-medium">{{ row.original.title }}</span>
          <p class="text-xs text-muted">
            {{ row.original.organisation
            }}<template v-if="row.original.class_name"> · {{ row.original.class_name }}</template>
          </p>
        </template>
        <template #status-cell="{ row }">
          <UBadge color="neutral" variant="subtle">{{
            vm.statusLabels[row.original.status] ?? row.original.status
          }}</UBadge>
        </template>
        <template #empty>{{ t('Keine Kurse auf dieser Seite.', 'No courses on this page.') }}</template>
      </UTable>
      <nav
        v-if="vm.pages > 1"
        class="flex flex-wrap items-center justify-between gap-2 pt-1"
        :aria-label="t('Kursseiten', 'Course pages')"
      >
        <UButton
          color="neutral"
          variant="outline"
          size="sm"
          class="rounded-full"
          :disabled="page <= 1"
          @click="emit('update:page', page - 1)"
          >{{ t('Vorherige Seite', 'Previous page') }}</UButton
        >
        <span class="text-xs text-muted tabular-nums" role="status">{{
          t(`Seite ${page} von ${vm.pages}`, `Page ${page} of ${vm.pages}`)
        }}</span>
        <UButton
          color="neutral"
          variant="outline"
          size="sm"
          class="rounded-full"
          :disabled="page >= vm.pages"
          @click="emit('update:page', page + 1)"
          >{{ t('Nächste Seite', 'Next page') }}</UButton
        >
      </nav>
    </UCard>

    <UCard
      v-if="vm.assessmentRows && report.assessment"
      :class="portalCardClass({ accent: 'lilac' })"
      :ui="{ body: 'grid gap-3' }"
    >
      <div class="flex flex-wrap items-start justify-between gap-2">
        <div class="space-y-1">
          <h2 class="font-display text-lg font-semibold">
            {{ t('Bewertungen und Abgaben je Kurs', 'Assessments and submissions by course') }}
          </h2>
          <p class="text-xs text-muted">
            {{
              t(
                `Kennzahlen-Version ${report.assessment.metric_version} · mindestens ${report.assessment.minimum_learner_count} beitragende Teilnehmende je Kurs.`,
                `Metric version ${report.assessment.metric_version} · minimum ${report.assessment.minimum_learner_count} contributing learners per course.`,
              )
            }}
          </p>
        </div>
        <UBadge color="primary" variant="subtle" class="tabular-nums"
          >v{{ report.assessment.metric_version }} · n ≥ {{ report.assessment.minimum_learner_count }}</UBadge
        >
      </div>
      <UTable
        :data="vm.assessmentRows"
        :columns="vm.assessmentColumns"
        :get-row-id="(r) => r.course_id"
        :caption="t('Bewertungen und Abgaben je Kurs', 'Assessments and submissions by course')"
        :ui="LEARNING_TABLE_UI"
      >
        <template #course-cell="{ row }">
          <NuxtLink
            v-if="row.original.course_status !== 'archived'"
            :to="{ path: '/courses', query: { run: row.original.course_id }, hash: '#course-gradebook' }"
            class="font-medium text-primary hover:underline"
            >{{ row.original.course_title }}</NuxtLink
          >
          <span v-else class="font-medium">{{ row.original.course_title }}</span>
        </template>
        <template v-for="metric in vm.avgFields" :key="metric.id" #[`${metric.id}-cell`]="{ row }">
          <span v-if="row.original[metric.id] === null">—</span>
          <span v-else class="inline-flex items-center gap-2">
            <span>{{ vm.fmtDec(row.original[metric.id]!) }}</span>
            <svg
              viewBox="0 0 48 6"
              class="h-1.5 w-12 shrink-0"
              role="img"
              :aria-label="`${row.original[metric.id]}%`"
            >
              <rect x="0" y="0" width="48" height="6" rx="3" class="fill-surface-muted" />
              <rect
                x="0"
                y="0"
                :width="vm.barPct(row.original[metric.id])"
                height="6"
                rx="3"
                :class="metric.cls"
              />
            </svg>
          </span>
        </template>
      </UTable>
    </UCard>

    <div class="grid min-w-0 gap-5 lg:grid-cols-2">
      <UCard
        v-if="vm.courseTrend.hasData"
        :class="portalCardClass({ accent: 'blue' })"
        :ui="{ body: 'grid gap-3' }"
      >
        <div class="flex flex-wrap items-center justify-between gap-2">
          <h2 class="font-display text-base font-semibold">
            {{ t('Beendete und bevorstehende Kurse je Monat', 'Finished and upcoming courses by month') }}
          </h2>
          <UButton
            color="neutral"
            variant="outline"
            size="xs"
            icon="i-lucide-table-2"
            class="rounded-full"
            :aria-pressed="showCourseTable"
            @click="showCourseTable = !showCourseTable"
            >{{ showCourseTable ? t('Diagramm', 'Chart') : t('Tabelle', 'Table') }}</UButton
          >
        </div>
        <UTable
          v-if="showCourseTable"
          :data="vm.courseTrendRows"
          :columns="vm.courseTrendColumns"
          :get-row-id="(r) => r.id"
          :ui="LEARNING_TABLE_UI"
        />
        <FinanceBarChart
          v-else
          :label="t('Kurse je Monat', 'Courses by month')"
          :labels="vm.monthLabels"
          :series="vm.courseTrend.series"
          :format="vm.fmtCount"
        />
      </UCard>
      <UCard :class="portalCardClass({ accent: 'mint' })" :ui="{ body: 'grid gap-3' }">
        <div class="flex flex-wrap items-center justify-between gap-2">
          <h2 class="font-display text-base font-semibold">
            {{ t('Teilnahmen und Abschlüsse nach Kursstart', 'Enrolments and completions by course start') }}
          </h2>
          <UButton
            color="neutral"
            variant="outline"
            size="xs"
            icon="i-lucide-table-2"
            class="rounded-full"
            :aria-pressed="showParticipationTable"
            @click="showParticipationTable = !showParticipationTable"
            >{{ showParticipationTable ? t('Diagramm', 'Chart') : t('Tabelle', 'Table') }}</UButton
          >
        </div>
        <UTable
          v-if="showParticipationTable"
          :data="vm.participationRows"
          :columns="vm.participationColumns"
          :get-row-id="(r) => r.id"
          :ui="LEARNING_TABLE_UI"
        />
        <FinanceLineChart
          v-else
          :label="t('Teilnahmen und Abschlüsse', 'Enrolments and completions')"
          :labels="vm.monthLabels"
          :series="vm.participationSeries"
          :format="vm.fmtCount"
        />
      </UCard>
    </div>

    <UCard :class="portalCardClass({ accent: 'peach' })" :ui="{ body: 'grid gap-3' }">
      <h2 class="font-display text-base font-semibold">
        {{ t('Erfasste Anwesenheit', 'Recorded attendance') }}
      </h2>
      <FinanceDonut
        v-if="vm.attendanceDonut.entries.length"
        :label="t('Erfasste Anwesenheit', 'Recorded attendance')"
        :entries="vm.attendanceDonut.entries"
        :format="vm.fmtCount"
      />
      <p v-else class="text-sm text-muted">
        {{
          t(
            'In der Auswahl liegen noch keine Anwesenheits- oder Abwesenheitseinträge vor.',
            'There are no present or absent records for this selection yet.',
          )
        }}
      </p>
      <p class="text-sm text-muted tabular-nums">
        {{ t('Entschuldigt', 'Excused') }}: {{ vm.fmtCount(vm.attendanceDonut.excused) }}
      </p>
      <p class="text-xs text-muted">
        {{
          t(
            'Die Quote nutzt bestätigte Einträge für beendete Termine. Entschuldigte und unmarkierte Einträge fließen nicht in die Quote ein.',
            'The rate uses verified records for finished sessions. Excused and unmarked entries are excluded from the rate.',
          )
        }}
      </p>
    </UCard>
  </div>
</template>
