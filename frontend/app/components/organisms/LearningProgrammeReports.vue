<script setup lang="ts">
import type { TableColumn } from '@nuxt/ui'
import { computed, ref } from 'vue'
import type { ProgramClassProgress, ProgramCohortGrades, ProgramGradeReport } from '~/lib/learning-programmes'

const props = defineProps<{
  canReadGrades: boolean
  canManageClasses: boolean
  busy: boolean
  classProgress: ProgramClassProgress[] | null
  ownReport: ProgramGradeReport | null
  cohortGrades: ProgramCohortGrades | null
}>()

const emit = defineEmits<{
  loadClasses: []
  loadOwnGrades: []
  loadCohort: [search: string, offset: number]
}>()

const search = ref('')
const offset = ref(0)

const classColumns: TableColumn<ProgramClassProgress>[] = [
  { accessorKey: 'class_name', header: 'Klasse' },
  { accessorKey: 'participants', header: 'Teilnehmende' },
  { accessorKey: 'participants_completed', header: 'Abgeschlossen' },
  { accessorKey: 'modules_completed', header: 'Module fertig' },
]

const cohortRows = computed(() =>
  (props.cohortGrades?.rows ?? []).map((row) => ({
    participant_id: row.participant_id,
    name: row.name,
    grade_count: row.report.grade_count,
    mean_percent: row.report.mean_percent !== null ? `${row.report.mean_percent.toFixed(1)} %` : '—',
  })),
)

type CohortSummaryRow = (typeof cohortRows.value)[number]

const cohortColumns: TableColumn<CohortSummaryRow>[] = [
  { accessorKey: 'name', header: 'Teilnehmende' },
  { accessorKey: 'grade_count', header: 'Noten' },
  { accessorKey: 'mean_percent', header: 'Ø Prozent' },
]

function loadPage(nextOffset: number) {
  offset.value = Math.max(0, nextOffset)
  emit('loadCohort', search.value, offset.value)
}
</script>
<template>
  <div class="grid min-w-0 gap-3">
    <div class="flex flex-wrap gap-2">
      <UButton
        v-if="canManageClasses"
        size="sm"
        color="neutral"
        variant="outline"
        icon="i-lucide-bar-chart-3"
        :disabled="busy"
        @click="emit('loadClasses')"
      >
        Klassenfortschritt laden
      </UButton>
      <UButton
        size="sm"
        color="neutral"
        variant="outline"
        icon="i-lucide-award"
        :disabled="busy"
        @click="emit('loadOwnGrades')"
      >
        Eigener Notenbericht
      </UButton>
      <UButton
        v-if="canReadGrades"
        size="sm"
        color="neutral"
        variant="outline"
        icon="i-lucide-users"
        :disabled="busy"
        @click="loadPage(0)"
      >
        Kohorten-Noten laden
      </UButton>
    </div>

    <div v-if="classProgress" class="grid gap-2">
      <h4 class="text-sm font-semibold">Klassenfortschritt</h4>
      <UTable v-if="classProgress.length" :data="classProgress" :columns="classColumns">
        <template #modules_completed-cell="{ row }">
          <span class="tabular-nums">
            {{ row.original.modules_completed }} / {{ row.original.module_slots }}
          </span>
        </template>
      </UTable>
      <p v-else class="text-xs text-muted">Keine Klassen zugeordnet.</p>
    </div>

    <div v-if="ownReport" class="grid gap-2 rounded-xl border border-default bg-elevated p-3">
      <div class="flex flex-wrap items-center justify-between gap-2">
        <h4 class="text-sm font-semibold">Notenbericht</h4>
        <UBadge color="primary" variant="subtle">
          Ø {{ ownReport.mean_percent !== null ? `${ownReport.mean_percent.toFixed(1)} %` : '—' }}
        </UBadge>
      </div>
      <p v-if="!ownReport.grades.length" class="text-xs text-muted">
        Noch keine veröffentlichten Noten in diesem Programm.
      </p>
      <ul v-else class="grid gap-1 text-xs">
        <li
          v-for="item in ownReport.grades"
          :key="`${item.course_id}:${item.revision}`"
          class="flex flex-wrap items-center justify-between gap-2"
        >
          <span>{{ item.position }}. {{ item.title }}</span>
          <span class="tabular-nums">
            {{ item.percent !== null ? `${item.percent} %` : 'Offen' }}
            <template v-if="item.passed !== null">
              · {{ item.passed ? 'Bestanden' : 'Nicht bestanden' }}
            </template>
          </span>
        </li>
      </ul>
    </div>

    <div v-if="cohortGrades && canReadGrades" class="grid gap-2">
      <div class="flex flex-wrap items-end justify-between gap-2">
        <h4 class="text-sm font-semibold">Kohorten-Noten</h4>
        <div class="flex items-center gap-2">
          <UInput v-model="search" size="xs" placeholder="Name suchen …" @keyup.enter="loadPage(0)" />
          <UButton size="xs" color="neutral" variant="outline" :disabled="busy" @click="loadPage(0)">
            Filtern
          </UButton>
        </div>
      </div>
      <UTable v-if="cohortRows.length" :data="cohortRows" :columns="cohortColumns" />
      <p v-else class="text-xs text-muted">Keine passenden Einträge.</p>
      <div v-if="offset > 0 || cohortGrades.more" class="flex justify-between gap-2">
        <UButton
          size="xs"
          color="neutral"
          variant="outline"
          :disabled="busy || offset === 0"
          @click="loadPage(offset - 30)"
        >
          Zurück
        </UButton>
        <UButton
          size="xs"
          color="neutral"
          variant="outline"
          :disabled="busy || !cohortGrades.more"
          @click="loadPage(offset + 30)"
        >
          Weiter
        </UButton>
      </div>
    </div>
  </div>
</template>
