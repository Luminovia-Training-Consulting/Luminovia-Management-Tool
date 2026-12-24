<script setup lang="ts">
import { computed, defineAsyncComponent, ref } from 'vue'
import ExportButton from '~/components/atoms/ExportButton.vue'
import SearchField from '~/components/atoms/SearchField.vue'
import { useCourseQuery } from '~/composables/useCourseQuery'
import { readGrades, markText, changeGrade, exportGrades, type GradeChange } from '~/lib/course-gradebook'
import type { CourseWorkspace } from '~/lib/course-workspace'
import { downloadCsv } from '~/lib/csv-export'
import { fromSelectValue, selectItem, toSelectValue, type PortalSelectItem } from '~/lib/select-items'
import { portalCardClass } from '~/lib/tones'
import CourseGradeRow from '~/components/organisms/CourseGradeRow.vue'
import CourseGradePolicy from '~/components/organisms/CourseGradePolicy.vue'
const CourseGradeHistory = defineAsyncComponent(() => import('./CourseGradeHistory.vue'))
import CourseFeedback from '~/components/molecules/CourseFeedback.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
const props = defineProps<{ room: CourseWorkspace }>()
const offset = ref(0)
const open = ref(false)
const search = ref('')
const gradeFilter = ref<'all' | 'published' | 'open' | 'passed' | 'failed'>('all')
function onGradeFilterChange(next: unknown) {
  const normalized = fromSelectValue(next)
  if (
    normalized === 'all' ||
    normalized === 'published' ||
    normalized === 'open' ||
    normalized === 'passed' ||
    normalized === 'failed'
  ) {
    gradeFilter.value = normalized
  }
}
const { value, status, reload, busy, notice, warning, save, transfer, transferError } = useCourseQuery(
  () => (open.value ? `${props.room.id}:${String(offset.value)}` : ''),
  (ctx) => readGrades(ctx, props.room, offset.value),
  { cacheKey: 'course:gradebook' },
)
const filteredLearners = computed(() => {
  const list = value.value?.learners ?? []
  const term = search.value.trim().toLocaleLowerCase('de')
  return list.filter((person) => {
    if (gradeFilter.value === 'published' && !person.grade) return false
    if (gradeFilter.value === 'open' && person.grade) return false
    if (gradeFilter.value === 'passed' && !person.best_attempt?.passed) return false
    if (gradeFilter.value === 'failed' && (!person.best_attempt || person.best_attempt.passed)) return false
    if (!term) return true
    return [person.name, markText(person.grade), markText(person.preview)].some((text) =>
      text.toLocaleLowerCase('de').includes(term),
    )
  })
})
function exportVisibleCsv() {
  if (!filteredLearners.value.length) return
  downloadCsv(
    `luminovia-noten-ansicht-${props.room.id.slice(0, 8)}.csv`,
    ['Name', 'Status', 'Bestversuch (%)', 'Bestanden', 'Vorschau', 'Veröffentlichte Note'],
    filteredLearners.value.map((person) => [
      person.name,
      person.status === 'completed' ? 'Abgeschlossen' : 'Eingeschrieben',
      person.best_attempt?.score ?? '',
      person.best_attempt ? (person.best_attempt.passed ? 'Ja' : 'Nein') : '',
      markText(person.preview),
      person.grade ? markText(person.grade) : 'Offen',
    ]),
  )
}
const publishableLearners = computed(() =>
  (value.value?.learners ?? []).filter((person) =>
    Boolean(person.best_attempt && person.preview && !person.grade),
  ),
)
function change(action: GradeChange) {
  void save((ctx, data) => changeGrade(ctx, props.room, data, action))
}
function bulkPublish() {
  const targets = publishableLearners.value
  if (!targets.length || !value.value?.policy) return
  void save(async (ctx, data) => {
    let published = 0
    let failed = 0
    for (const person of targets) {
      if (ctx.signal.aborted) return
      try {
        await changeGrade(ctx, props.room, data, { kind: 'publish', user: person.user_id, reason: '' })
        published++
      } catch {
        failed++
      }
    }
    if (published === 0 && failed > 0) throw new Error('bulk_publish_failed')
    if (failed > 0) throw new Error('bulk_publish_partial')
  }, `${targets.length} Noten veröffentlicht.`)
}
const gradeFilterItems = computed<PortalSelectItem[]>(() => [
  selectItem(`Alle (${value.value?.learners.length ?? 0})`, 'all'),
  selectItem('Veröffentlicht', 'published'),
  selectItem('Offen', 'open'),
  selectItem('Bestanden', 'passed'),
  selectItem('Nicht bestanden', 'failed'),
])
</script>
<template>
  <UCard
    :class="[portalCardClass({ accent: 'yellow' }), 'min-w-0 wrap-anywhere']"
    :ui="{ body: 'grid min-w-0 gap-3 p-4' }"
  >
    <h3 class="font-display flex items-center gap-2 font-semibold">
      <UIcon name="i-lucide-graduation-cap" class="size-4 text-tone" aria-hidden="true" />
      Bewertungen zum Wissenscheck
    </h3>
    <UButton
      color="neutral"
      variant="outline"
      class="justify-self-start rounded-full"
      :aria-expanded="open"
      :disabled="busy"
      @click="open = !open"
      >{{ open ? 'Bewertungen schließen' : 'Bewertungen öffnen' }}</UButton
    >
    <template v-if="open">
      <CourseFeedback :notice="notice" :warning="warning" @reload="reload" />
      <AsyncState v-if="!value" :state="status" variant="rows" :count="4" @retry="reload" />
      <fieldset v-else :disabled="busy || !!warning" class="grid min-w-0 gap-3">
        <template v-if="room.access.staff">
          <p v-if="value.policy">Bewertungsschlüssel · Version {{ value.policy.version }}</p>
          <CourseGradePolicy
            v-if="value.can_manage && room.writable"
            :key="`${room.id}:${value.policy?.version ?? 0}`"
            :book="value"
            @change="change"
          />
          <div class="flex flex-wrap items-center gap-2">
            <UButton
              v-if="value.can_manage && room.writable && value.policy && publishableLearners.length"
              color="primary"
              variant="soft"
              size="sm"
              class="rounded-full"
              :disabled="busy"
              @click="bulkPublish"
            >
              Alle offenen Ergebnisse veröffentlichen ({{ publishableLearners.length }})
            </UButton>
            <ExportButton
              format="csv"
              class="justify-self-start"
              @click="transfer((ctx) => exportGrades(ctx, room))"
              >Veröffentlichte Noten als CSV</ExportButton
            >
            <ExportButton
              v-if="value.learners.length"
              format="csv"
              :disabled="!filteredLearners.length"
              @click="exportVisibleCsv"
              >Ansicht als CSV</ExportButton
            >
          </div>
          <div v-if="value.learners.length" class="grid gap-2 sm:grid-cols-[minmax(0,1fr)_auto]">
            <SearchField
              v-model="search"
              label="Teilnehmende durchsuchen"
              placeholder="Name oder Bewertung suchen"
            />
            <USelect
              :model-value="toSelectValue(gradeFilter)"
              :items="gradeFilterItems"
              value-key="value"
              label-key="label"
              aria-label="Bewertungsstatus filtern"
              @update:model-value="onGradeFilterChange"
            />
          </div>
          <UAlert
            v-if="transferError"
            color="error"
            variant="subtle"
            role="alert"
            :description="transferError"
          />
          <AsyncState
            v-if="!value.learners.length"
            state="empty"
            message="Keine Teilnehmenden auf dieser Seite."
          />
          <AsyncState
            v-else-if="!filteredLearners.length"
            state="empty"
            message="Keine Teilnehmenden entsprechen den Filtern."
          />
          <CourseGradeRow
            v-for="person in filteredLearners"
            :key="`${person.user_id}:${person.grade?.revision ?? 0}:${person.best_attempt?.id ?? ''}`"
            :row="person"
            :policy="value.policy"
            :editable="value.can_manage && room.writable"
            @change="change"
          >
            <CourseGradeHistory v-if="person.grade" :room="room" :user="person.user_id" />
          </CourseGradeRow>
          <nav
            v-if="offset || value.total > 20"
            aria-label="Notenseiten"
            class="flex flex-wrap items-center justify-between gap-2"
          >
            <UButton
              color="neutral"
              variant="outline"
              class="rounded-full"
              :disabled="!offset"
              @click="offset -= 20"
              >Zurück</UButton
            >
            Seite {{ offset / 20 + 1 }}
            <UButton
              color="neutral"
              variant="outline"
              class="rounded-full"
              :disabled="offset + 20 >= value.total"
              @click="offset += 20"
              >Weiter</UButton
            >
          </nav>
        </template>
        <template v-else-if="value.own_grade"
          ><p>Deine Note · {{ markText(value.own_grade) }}</p>
          <CourseGradeHistory :room="room" :user="null"
        /></template>
        <AsyncState v-else state="empty" message="Noch keine Bewertung veröffentlicht." />
      </fieldset>
    </template>
  </UCard>
</template>
