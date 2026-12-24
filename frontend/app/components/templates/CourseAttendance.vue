<script setup lang="ts">
import { computed, ref } from 'vue'
import { useRuntimeConfig } from '#app'
import PortalDisclosure from '~/components/atoms/PortalDisclosure.vue'
import { downloadCourseDocument } from '~/lib/document-download'
import { attachRegister, type CourseAttachment } from '~/lib/course-attachment'
import CourseAttachmentPicker from '~/components/molecules/CourseAttachmentPicker.vue'
import { useCourseQuery } from '~/composables/useCourseQuery'
import { courseTime } from '~/lib/course-library'
import { fromSelectValue, selectItem, toSelectValue } from '~/lib/select-items'
import { downloadable, type CourseWorkspace } from '~/lib/course-workspace'
import { readRegister, markRegister, type AttendanceRow, type RegisterEdit } from '~/lib/course-attendance'
import ExportButton from '~/components/atoms/ExportButton.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import CourseFeedback from '~/components/molecules/CourseFeedback.vue'
import CourseRoster from '~/components/organisms/CourseRoster.vue'
const props = defineProps<{ room: CourseWorkspace; zone: string | null }>()
defineEmits<{ download: [id: string] }>()
const id = ref('')
const sessionItems = computed(() => [
  selectItem('Termin auswählen', ''),
  ...props.room.registerSessions.map((item) =>
    selectItem(
      `${courseTime(item.starts_at, props.zone)} – ${courseTime(item.ends_at, props.zone)}`,
      item.id,
    ),
  ),
])
const config = useRuntimeConfig().public
const { value, status, reload, save, busy, notice, warning, transfer, transferError } = useCourseQuery(
  () => id.value,
  (ctx) => readRegister(ctx, props.room, id.value),
  { cacheKey: 'course:attendance' },
)
function mark(row: AttendanceRow, change: RegisterEdit) {
  void save(
    (ctx, data) => markRegister(ctx, props.room, id.value, data, row, change),
    'Anwesenheit gespeichert.',
  )
}
function markAllPresent(rows: AttendanceRow[]) {
  if (!rows.length) return
  void save(async (ctx, data) => {
    let saved = 0
    let failed = 0
    for (const row of rows) {
      if (ctx.signal.aborted) return
      try {
        await markRegister(ctx, props.room, id.value, data, row, {
          status: 'present',
          arrival: '',
          departure: '',
          note: row.note,
          reason: '',
        })
        saved++
      } catch {
        failed++
      }
    }
    if (saved === 0 && failed > 0) throw new Error('bulk_failed')
    if (failed > 0) throw new Error('bulk_partial')
  }, `${rows.length} offene Teilnehmende als anwesend markiert.`)
}
function download(format: 'pdf' | 'csv') {
  void transfer((ctx, data) =>
    downloadCourseDocument({
      ...ctx,
      config,
      name: 'Anwesenheit-' + data.session_id + '.' + format,
      courseDocument: {
        kind: props.room.academy ? 'attendance' : 'attendance_session',
        id: data.session_id,
        format,
      },
    }),
  )
}
function upload(entry: CourseAttachment) {
  void transfer(async (ctx, data) => {
    await attachRegister({ ...ctx, config }, props.room, data, entry)
    if (!ctx.signal.aborted) reload()
  })
}
function evidence(key: string) {
  void transfer(async (ctx, data) => {
    const item = data.evidence.find((row) => row.id === key)
    if (!props.room.academy || !item || item.resource_id !== null) throw new Error('denied')
    await downloadCourseDocument({
      ...ctx,
      config,
      name: item.name,
      courseDocument: { kind: 'attendance_evidence', id: item.id },
    })
  })
}
</script>
<template>
  <section class="grid min-w-0 gap-3">
    <h3 class="font-semibold">Anwesenheitsliste</h3>
    <label class="grid gap-1 text-sm">
      <span class="font-medium">Termin</span>
      <USelect
        :model-value="toSelectValue(id)"
        :items="sessionItems"
        :disabled="busy"
        @update:model-value="id = fromSelectValue($event)"
      />
    </label>
    <template v-if="id">
      <CourseFeedback :notice="notice" :warning="warning" @reload="reload" />
      <AsyncState v-if="!value" :state="status" @retry="reload" />
      <CourseRoster
        v-else
        :key="value.session_id"
        :data="value"
        :disabled="busy || !!warning || !room.writable"
        @save="mark"
        @bulk-mark-present="markAllPresent"
      />
      <PortalDisclosure v-if="value?.evidence.length" label="Nachweise">
        <div v-for="entry in value.evidence" :key="entry.id" class="grid min-w-0 gap-2 pt-2 wrap-anywhere">
          <p>{{ entry.name }} · {{ courseTime(entry.attached_at, value.time_zone) }}</p>
          <UButton
            v-if="room.academy && entry.resource_id === null"
            color="neutral"
            variant="outline"
            class="justify-self-start"
            :disabled="busy"
            @click="evidence(entry.id)"
            >Nachweis herunterladen</UButton
          >
          <UButton
            v-else-if="
              room.resources.some(
                (file) =>
                  file.id === entry.resource_id && file.version_id === entry.version_id && downloadable(file),
              ) && entry.resource_id
            "
            color="neutral"
            variant="outline"
            class="justify-self-start"
            :disabled="busy"
            @click="$emit('download', entry.resource_id)"
            >Nachweis herunterladen</UButton
          >
        </div>
      </PortalDisclosure>
      <template v-if="value && !warning">
        <div class="flex flex-wrap gap-2">
          <ExportButton format="pdf" :disabled="busy" @click="download('pdf')">Liste als PDF</ExportButton>
          <ExportButton format="csv" :disabled="busy" @click="download('csv')">Liste als CSV</ExportButton>
        </div>
        <PortalDisclosure v-if="room.writable" label="Nachweis hinzufügen">
          <CourseAttachmentPicker
            pdf
            :disabled="busy"
            label="Anwesenheitsnachweis hochladen"
            @upload="upload"
          />
        </PortalDisclosure>
        <UAlert
          v-if="transferError"
          color="error"
          variant="subtle"
          role="alert"
          :description="transferError"
        />
      </template>
      <UButton
        v-if="value && !warning"
        color="neutral"
        variant="outline"
        class="justify-self-start"
        :disabled="busy"
        @click="reload"
        >Liste aktualisieren</UButton
      >
    </template>
  </section>
</template>
