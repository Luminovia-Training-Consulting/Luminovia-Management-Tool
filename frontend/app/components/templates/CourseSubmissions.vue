<script setup lang="ts">
import { computed, ref } from 'vue'
import ExportButton from '~/components/atoms/ExportButton.vue'
import SearchField from '~/components/atoms/SearchField.vue'
import CourseSubmissionForm from '~/components/molecules/CourseSubmissionForm.vue'
import CourseSubmissionWithdrawDialog from '~/components/molecules/CourseSubmissionWithdrawDialog.vue'
import CourseSubmissionList from '~/components/organisms/CourseSubmissionList.vue'
import { useCourseSubmissions } from '~/composables/courses/useCourseSubmissions'
import { courseTime } from '~/lib/course-library'
import { downloadCsv } from '~/lib/csv-export'
import type { CourseWorkspace, WorkspaceContext } from '~/lib/course-workspace'
import { portalCardClass } from '~/lib/tones'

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
  <UCard
    v-if="!opened"
    id="course-submissions"
    :class="[portalCardClass({ accent: 'peach' }), 'rounded-2xl text-sm']"
    :ui="{ body: 'flex flex-wrap items-center justify-between gap-3 p-4' }"
  >
    <h3 class="font-display text-base font-semibold">Kursabgaben</h3>
    <UButton color="neutral" variant="outline" class="rounded-full" @click="opened = true"
      >Abgaben öffnen</UButton
    >
  </UCard>
  <UCard
    v-else
    id="course-submissions"
    :class="[portalCardClass({ accent: 'peach' }), 'min-w-0 rounded-2xl text-sm']"
    :ui="{ body: 'grid min-w-0 gap-4 p-4' }"
  >
    <div class="flex flex-wrap items-center justify-between gap-2">
      <h3 class="font-display text-base font-semibold">Kursabgaben</h3>
      <UButton
        color="neutral"
        variant="outline"
        size="sm"
        class="rounded-full"
        :disabled="loading || busy"
        @click="refresh"
        >Abgaben aktualisieren</UButton
      >
    </div>
    <UAlert v-if="notice" color="success" variant="soft" role="status" :description="notice" />
    <UAlert v-if="actionError" color="error" variant="soft" role="alert" :description="actionError" />
    <UAlert v-if="loading" color="info" variant="soft" role="status" description="Abgaben werden geladen …" />
    <div v-if="loadError" class="grid gap-2">
      <UAlert color="error" variant="soft" role="alert" :description="loadError" />
      <UButton
        color="neutral"
        variant="outline"
        size="sm"
        class="justify-self-start rounded-full"
        @click="refresh"
        >Erneut versuchen</UButton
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
      <UButton
        v-if="room.writable && page.can_manage"
        color="neutral"
        variant="soft"
        class="justify-self-start rounded-full"
        :disabled="busy || disabled"
        @click="toggleEnabled"
        >{{ page.enabled ? 'Abgaben deaktivieren' : 'Abgaben aktivieren' }}</UButton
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
  </UCard>
  <CourseSubmissionWithdrawDialog
    :entry="confirmWithdraw"
    :busy="busy"
    @close="confirmWithdraw = null"
    @confirm="confirmRemove"
  />
</template>
