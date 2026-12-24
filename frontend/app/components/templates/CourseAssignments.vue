<script setup lang="ts">
import { computed, defineAsyncComponent, ref } from 'vue'
import ExportButton from '~/components/atoms/ExportButton.vue'
import SearchField from '~/components/atoms/SearchField.vue'
import AssignmentSelectorBar from '~/components/molecules/AssignmentSelectorBar.vue'
import AssignmentStatusHeader from '~/components/molecules/AssignmentStatusHeader.vue'
const CourseAssignmentEditor = defineAsyncComponent(
  () => import('~/components/organisms/CourseAssignmentEditor.vue'),
)
const CourseAssignmentDetail = defineAsyncComponent(
  () => import('~/components/templates/CourseAssignmentDetail.vue'),
)
import Button from '~/components/ui/Button.vue'
import Card from '~/components/ui/Card.vue'
import Select from '~/components/ui/Select.vue'
import { useCourseAssignments } from '~/composables/courses/useCourseAssignments'
import { courseTime } from '~/lib/course-library'
import { downloadCsv } from '~/lib/csv-export'
import type { CourseWorkspace, WorkspaceContext } from '~/lib/course-workspace'

const props = withDefaults(
  defineProps<{
    ctx: WorkspaceContext
    room: CourseWorkspace
    zone: string
    disabled?: boolean
    eager?: boolean
  }>(),
  { eager: true },
)

const {
  opened,
  selected,
  creating,
  offset,
  reloadTick,
  loading,
  detailBusy,
  loadError,
  actionError,
  notice,
  editorConflict,
  projection,
  busy,
  resetKey,
  isPlanningOnly,
  canManage,
  detail,
  effectiveZone,
  chooseAssignment,
  startCreate,
  refresh,
  describeActionError,
  handleChange,
} = useCourseAssignments({
  ctx: computed(() => props.ctx),
  room: computed(() => props.room),
  zone: computed(() => props.zone),
  disabled: computed(() => Boolean(props.disabled)),
  eager: computed(() => props.eager),
})

const search = ref('')
const statusFilter = ref<'all' | 'published' | 'draft'>('all')
const filteredAssignments = computed(() => {
  const list = projection.value?.assignments ?? []
  const term = search.value.trim().toLocaleLowerCase('de')
  return list.filter((item) => {
    if (statusFilter.value === 'published' && item.published_version === null) return false
    if (statusFilter.value === 'draft' && item.published_version !== null) return false
    return !term || item.title.toLocaleLowerCase('de').includes(term)
  })
})
function exportAssignmentsCsv() {
  if (!filteredAssignments.value.length) return
  downloadCsv(
    `luminovia-aufgaben-${props.room.id.slice(0, 8)}.csv`,
    ['Titel', 'Frist', 'Status', 'Version'],
    filteredAssignments.value.map((item) => [
      item.title,
      courseTime(item.due_at, effectiveZone.value),
      item.published_version !== null ? 'Veröffentlicht' : 'Entwurf',
      item.published_version ?? '',
    ]),
  )
}
</script>

<template>
  <Card
    v-if="!opened"
    id="course-assignments"
    accent="lilac"
    class="flex flex-wrap items-center justify-between gap-3 rounded-2xl p-4 text-sm"
  >
    <h3 class="font-display text-base font-semibold">Kursaufgaben</h3>
    <Button variant="outline" shape="pill" @click="opened = true">Aufgaben öffnen</Button>
  </Card>
  <Card v-else id="course-assignments" accent="lilac" class="grid min-w-0 gap-4 rounded-2xl p-4 text-sm">
    <AssignmentStatusHeader
      :writable="room.writable"
      :is-planning-only="isPlanningOnly"
      :notice="notice"
      :action-error="actionError"
      :loading="loading"
      :busy="busy"
      :load-error="loadError"
      :selected="selected"
      @refresh="refresh"
      @show-all="chooseAssignment('')"
    />
    <template v-if="projection">
      <div
        v-if="projection.assignments.length"
        class="grid gap-2 sm:grid-cols-[minmax(0,1fr)_auto_auto] sm:items-center"
      >
        <SearchField v-model="search" label="Aufgaben durchsuchen" placeholder="Aufgabentitel suchen" />
        <Select v-model="statusFilter" aria-label="Aufgabenstatus filtern">
          <option value="all">Alle ({{ projection.assignments.length }})</option>
          <option value="published">Veröffentlicht</option>
          <option value="draft">Entwurf</option>
        </Select>
        <ExportButton format="csv" :disabled="!filteredAssignments.length" @click="exportAssignmentsCsv">
          CSV
        </ExportButton>
      </div>
      <AssignmentSelectorBar
        :assignments="filteredAssignments"
        :selected="selected"
        :creating="creating"
        :can-manage="canManage"
        :disabled="busy || !!disabled"
        @choose="chooseAssignment"
        @create="startCreate"
      />
      <CourseAssignmentEditor
        v-if="canManage && creating"
        :zone="effectiveZone"
        :disabled="busy || !!disabled"
        :conflict="editorConflict"
        @change="handleChange"
        @cancel="creating = false"
        @reload="refresh"
      />
      <CourseAssignmentDetail
        v-else-if="detail"
        :ctx="ctx"
        :room="room"
        :projection="projection"
        :detail="detail"
        :zone="effectiveZone"
        :offset="offset"
        :busy="busy"
        :loading="loading"
        :disabled="disabled"
        :editor-conflict="editorConflict"
        :reset-key="resetKey"
        :describe-error="describeActionError"
        @change="handleChange"
        @cancel="chooseAssignment('')"
        @reload="reloadTick++"
        @update:offset="offset = $event"
        @update:busy="detailBusy = $event"
        @notice="notice = $event"
        @error="actionError = $event"
      />
    </template>
  </Card>
</template>
