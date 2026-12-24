<script setup lang="ts">
import { computed, ref } from 'vue'
import ExportButton from '~/components/atoms/ExportButton.vue'
import SearchField from '~/components/atoms/SearchField.vue'
import CourseSubmissionForm from '~/components/molecules/CourseSubmissionForm.vue'
import CourseSubmissionWithdrawDialog from '~/components/molecules/CourseSubmissionWithdrawDialog.vue'
import CourseSubmissionList from '~/components/organisms/CourseSubmissionList.vue'
import Alert from '~/components/ui/Alert.vue'
import Button from '~/components/ui/Button.vue'
import Card from '~/components/ui/Card.vue'
import { useCourseSubmissions } from '~/composables/courses/useCourseSubmissions'
import { courseTime } from '~/lib/course-library'
import { downloadCsv } from '~/lib/csv-export'
import type { CourseWorkspace, WorkspaceContext } from '~/lib/course-workspace'

const props = withDefaults(
  defineProps<{
    ctx: WorkspaceContext
    room: CourseWorkspace
    zone?: string | null
    disabled?: boolean
    eager?: boolean
  }>(),
  { eager: true },
)

const {
  opened,
  cursors,
  page,
  loading,
  busy,
  loadError,
  actionError,
  notice,
  upload,
  confirmWithdraw,
  effectiveZone,
  refresh,
  toggleEnabled,
  selectFile,
  sendUpload,
  downloadEntry,
  confirmRemove,
} = useCourseSubmissions({
  ctx: computed(() => props.ctx),
  room: computed(() => props.room),
  zone: computed(() => props.zone),
  disabled: computed(() => Boolean(props.disabled)),
  eager: computed(() => props.eager),
})

const search = ref('')
const filteredEntries = computed(() => {
  const list = page.value?.entries ?? []
  const term = search.value.trim().toLocaleLowerCase('de')
  if (!term) return list
  return list.filter((entry) =>
    [entry.name, entry.participant ?? ''].some((text) => text.toLocaleLowerCase('de').includes(term)),
  )
})
function exportSubmissionsCsv() {
  if (!filteredEntries.value.length) return
  downloadCsv(
    `luminovia-abgaben-${props.room.id.slice(0, 8)}.csv`,
    ['Datei', 'Teilnehmende:r', 'Größe (Bytes)', 'Eingereicht am'],
    filteredEntries.value.map((entry) => [
      entry.name,
      entry.participant ?? '',
      entry.size_bytes,
      courseTime(entry.submitted_at, effectiveZone.value),
    ]),
  )
}
</script>

<template>
  <Card
    v-if="!opened"
    id="course-submissions"
    accent="peach"
    class="flex flex-wrap items-center justify-between gap-3 rounded-2xl p-4 text-sm"
  >
    <h3 class="font-display text-base font-semibold">Kursabgaben</h3>
    <Button variant="outline" shape="pill" @click="opened = true">Abgaben öffnen</Button>
  </Card>
  <Card v-else id="course-submissions" accent="peach" class="grid min-w-0 gap-4 rounded-2xl p-4 text-sm">
    <div class="flex flex-wrap items-center justify-between gap-2">
      <h3 class="font-display text-base font-semibold">Kursabgaben</h3>
      <Button variant="outline" size="sm" shape="pill" :disabled="loading || busy" @click="refresh"
        >Abgaben aktualisieren</Button
      >
    </div>
    <Alert v-if="notice" tone="success">{{ notice }}</Alert>
    <Alert v-if="actionError" tone="destructive">{{ actionError }}</Alert>
    <Alert v-if="loading" tone="info">Abgaben werden geladen …</Alert>
    <div v-if="loadError" class="grid gap-2">
      <Alert tone="destructive">{{ loadError }}</Alert>
      <Button variant="outline" size="sm" shape="pill" class="justify-self-start" @click="refresh"
        >Erneut versuchen</Button
      >
    </div>
    <template v-if="page">
      <p class="text-muted-foreground">
        {{
          !room.writable
            ? 'Kursabgaben sind derzeit schreibgeschützt.'
            : page.enabled
              ? 'Die Dateiabgabe ist für diesen Kurs geöffnet.'
              : 'Die Dateiabgabe ist derzeit geschlossen.'
        }}
      </p>
      <Button
        v-if="room.writable && page.can_manage"
        variant="secondary"
        shape="pill"
        class="justify-self-start"
        :disabled="busy || disabled"
        @click="toggleEnabled"
        >{{ page.enabled ? 'Abgaben deaktivieren' : 'Abgaben aktivieren' }}</Button
      >
      <CourseSubmissionForm
        v-if="room.writable && page.can_upload"
        :upload="upload"
        :disabled="busy || disabled"
        @select="selectFile"
        @submit="sendUpload"
      />
      <div v-if="page.entries.length" class="grid gap-2 sm:grid-cols-[minmax(0,1fr)_auto] sm:items-center">
        <SearchField
          v-model="search"
          label="Abgaben durchsuchen"
          placeholder="Dateiname oder Teilnehmende:r suchen"
        />
        <ExportButton format="csv" :disabled="!filteredEntries.length" @click="exportSubmissionsCsv">
          CSV
        </ExportButton>
      </div>
      <CourseSubmissionList
        :entries="filteredEntries"
        :zone="effectiveZone"
        :writable="room.writable"
        :disabled="busy || disabled"
        :pagination-disabled="busy || loading"
        :has-previous="cursors.length > 0"
        :has-next="Boolean(page.next)"
        @download="downloadEntry"
        @withdraw="confirmWithdraw = $event"
        @previous="cursors = cursors.slice(0, -1)"
        @next="page.next && (cursors = [...cursors, page.next])"
      />
    </template>
  </Card>
  <CourseSubmissionWithdrawDialog
    :entry="confirmWithdraw"
    :busy="busy"
    @close="confirmWithdraw = null"
    @confirm="confirmRemove"
  />
</template>
