<script setup lang="ts">
import CourseClassroom from '~/components/organisms/CourseClassroom.vue'
import CourseAttendance from './CourseAttendance.vue'
import CourseProgress from './CourseProgress.vue'
import CourseGradebook from './CourseGradebook.vue'
import CourseCloseout from './CourseCloseout.vue'
import CourseStudio from './CourseStudio.vue'
import CourseAssignments from './CourseAssignments.vue'
import CourseSubmissions from './CourseSubmissions.vue'
import AcademyPlanning from './AcademyPlanning.vue'
import CourseSeriesRevision from './CourseSeriesRevision.vue'
import Button from '~/components/ui/Button.vue'
import type { ClassroomChange, CourseWorkspace, WorkspaceContext } from '~/lib/course-workspace'

defineProps<{
  ctx?: WorkspaceContext
  workspace: CourseWorkspace
  run: string
  zone: string | null
  permissions: readonly string[]
  section?: 'teaching' | 'materials' | 'assignments' | 'submissions'
  busy: boolean
  locked: boolean
  error: string
  eagerCoursework?: boolean
}>()

defineEmits<{
  teach: [action: ClassroomChange]
  download: [id: string]
  refresh: []
}>()
</script>

<template>
  <p v-if="busy" role="status">Änderung wird gespeichert …</p>
  <p v-if="error" role="alert" class="text-danger">{{ error }}</p>
  <AcademyPlanning
    v-if="workspace.academy && workspace.access.manager"
    :room="workspace"
    :disabled="busy || locked"
    @reload="$emit('refresh')"
  />
  <CourseSeriesRevision
    v-if="workspace.academy && workspace.access.manager && workspace.writable"
    :run="run"
    :disabled="busy || locked"
    @changed="$emit('refresh')"
  />
  <CourseStudio
    v-if="(workspace.academy || workspace.lms) && (workspace.access.learner || workspace.access.staff)"
    :room="workspace"
    :disabled="busy || locked"
    @download="$emit('download', $event)"
  />
  <CourseClassroom
    v-if="!workspace.academy || workspace.lms"
    :room="workspace"
    :zone="zone ?? workspace.zone ?? null"
    :busy="busy"
    :locked="locked || !workspace.writable"
    @change="$emit('teach', $event)"
  />
  <CourseProgress
    v-if="
      workspace.lms &&
      ctx &&
      (workspace.access.learner || workspace.exams?.required || workspace.exams?.documents.length)
    "
    :room="workspace"
    :ctx="ctx"
    :disabled="busy || locked"
    @reload="$emit('refresh')"
  />
  <CourseAssignments
    v-if="
      !section &&
      workspace.lms &&
      ctx &&
      (workspace.access.staff || workspace.access.learner || (!workspace.academy && workspace.access.client))
    "
    :ctx="ctx"
    :room="workspace"
    :zone="zone ?? workspace.zone ?? 'Europe/Berlin'"
    :disabled="busy || locked"
    :eager="Boolean(eagerCoursework)"
  />
  <CourseSubmissions
    v-if="
      !section &&
      workspace.lms &&
      ctx &&
      (workspace.access.staff || workspace.access.learner || (!workspace.academy && workspace.access.client))
    "
    :ctx="ctx"
    :room="workspace"
    :zone="zone ?? workspace.zone ?? null"
    :disabled="busy || locked"
    :eager="Boolean(eagerCoursework)"
  />
  <CourseCloseout
    v-if="
      !workspace.academy &&
      workspace.lms &&
      workspace.access.manager &&
      permissions.includes('courses.manage') &&
      ctx
    "
    :key="run"
    :ctx="{ ...ctx, permissions }"
    :run="run"
    :zone="zone ?? workspace.zone ?? 'Europe/Berlin'"
  />
  <CourseGradebook
    v-if="workspace.lms && (workspace.access.staff || workspace.access.learner)"
    :room="workspace"
  />
  <CourseAttendance
    v-if="workspace.registerSessions.length"
    :room="workspace"
    :zone="zone ?? workspace.zone ?? null"
    @download="$emit('download', $event)"
  />
  <Button variant="outline" :disabled="busy" @click="$emit('refresh')">Unterricht aktualisieren</Button>
</template>
