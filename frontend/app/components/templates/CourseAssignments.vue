<script setup lang="ts">
import { computed } from 'vue'
import AssignmentSelectorBar from '~/components/molecules/AssignmentSelectorBar.vue'
import AssignmentStatusHeader from '~/components/molecules/AssignmentStatusHeader.vue'
import CourseAssignmentEditor from '~/components/organisms/CourseAssignmentEditor.vue'
import CourseAssignmentDetail from '~/components/templates/CourseAssignmentDetail.vue'
import Button from '~/components/ui/Button.vue'
import Card from '~/components/ui/Card.vue'
import { useCourseAssignments } from '~/composables/courses/useCourseAssignments'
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
      <AssignmentSelectorBar
        :assignments="projection.assignments"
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
