<script setup lang="ts">
import { computed } from 'vue'
import CourseSubmissionForm from '~/components/molecules/CourseSubmissionForm.vue'
import CourseSubmissionWithdrawDialog from '~/components/molecules/CourseSubmissionWithdrawDialog.vue'
import CourseSubmissionList from '~/components/organisms/CourseSubmissionList.vue'
import Button from '~/components/ui/Button.vue'
import Card from '~/components/ui/Card.vue'
import { useCourseSubmissions } from '~/composables/courses/useCourseSubmissions'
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
</script>

<template>
  <Card
    v-if="!opened"
    id="course-submissions"
    class="flex flex-wrap items-center justify-between gap-3 p-4 text-sm"
  >
    <h3 class="text-base font-semibold">Kursabgaben</h3>
    <Button variant="outline" @click="opened = true">Abgaben öffnen</Button>
  </Card>
  <Card v-else id="course-submissions" class="grid min-w-0 gap-4 p-4 text-sm">
    <div class="flex flex-wrap items-center justify-between gap-2">
      <h3 class="text-base font-semibold">Kursabgaben</h3>
      <Button variant="outline" size="sm" :disabled="loading || busy" @click="refresh"
        >Abgaben aktualisieren</Button
      >
    </div>
    <p v-if="notice" role="status" class="text-success">{{ notice }}</p>
    <p v-if="actionError" role="alert" class="text-danger">{{ actionError }}</p>
    <p v-if="loading" role="status" class="text-muted-foreground">Abgaben werden geladen …</p>
    <div v-if="loadError" role="alert" class="grid gap-2">
      <p class="text-danger">{{ loadError }}</p>
      <Button variant="outline" size="sm" class="justify-self-start" @click="refresh"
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
      <CourseSubmissionList
        :entries="page.entries"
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
