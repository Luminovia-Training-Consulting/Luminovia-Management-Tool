<script setup lang="ts">
import { defineAsyncComponent } from 'vue'
const CourseClassroom = defineAsyncComponent(() => import('~/components/organisms/CourseClassroom.vue'))
const CourseAttendance = defineAsyncComponent(() => import('./CourseAttendance.vue'))
const CourseProgress = defineAsyncComponent(() => import('./CourseProgress.vue'))
const CourseGradebook = defineAsyncComponent(() => import('./CourseGradebook.vue'))
const CourseCloseout = defineAsyncComponent(() => import('./CourseCloseout.vue'))
const CourseStudio = defineAsyncComponent(() => import('./CourseStudio.vue'))
const CourseAssignments = defineAsyncComponent(() => import('./CourseAssignments.vue'))
const CourseSubmissions = defineAsyncComponent(() => import('./CourseSubmissions.vue'))
const AcademyPlanning = defineAsyncComponent(() => import('./AcademyPlanning.vue'))
const CourseSeriesRevision = defineAsyncComponent(() => import('./CourseSeriesRevision.vue'))
const CourseWithdrawal = defineAsyncComponent(() => import('./CourseWithdrawal.vue'))
import type { ClassroomChange, CourseWorkspace, WorkspaceContext } from '~/lib/course-workspace'
import { portalCardClass } from '~/lib/tones'

defineProps<{
  ctx?: WorkspaceContext
  workspace: CourseWorkspace
  run: string
  zone: string | null
  permissions: readonly string[]
  section?: 'teaching' | 'materials' | 'assignments' | 'submissions' | 'exams' | 'enrolments' | 'lti'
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
  <UAlert v-if="busy" color="info" variant="subtle" role="status" description="Änderung wird gespeichert …" />
  <UAlert v-if="error" color="error" variant="subtle" role="alert" :description="error" />
  <UCard
    v-if="workspace.academy && workspace.access.manager"
    :class="[portalCardClass({ accent: 'blue' }), 'min-w-0']"
  >
    <AcademyPlanning :room="workspace" :disabled="busy || locked" @reload="$emit('refresh')" />
  </UCard>
  <UCard
    v-if="workspace.academy && workspace.access.manager && workspace.writable"
    :class="[portalCardClass({ accent: 'peach' }), 'min-w-0']"
  >
    <CourseSeriesRevision :run="run" :disabled="busy || locked" @changed="$emit('refresh')" />
  </UCard>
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
  <UCard v-if="workspace.registerSessions.length" :class="[portalCardClass({ accent: 'mint' }), 'min-w-0']">
    <CourseAttendance
      :room="workspace"
      :zone="zone ?? workspace.zone ?? null"
      @download="$emit('download', $event)"
    />
  </UCard>
  <CourseWithdrawal
    v-if="ctx && workspace.access.learner && !workspace.ended"
    :ctx="ctx"
    :room="workspace"
    :zone="zone ?? workspace.zone ?? 'Europe/Berlin'"
  />
  <div class="flex justify-start">
    <UButton
      color="primary"
      variant="soft"
      icon="i-lucide-refresh-cw"
      class="rounded-full"
      :disabled="busy"
      @click="$emit('refresh')"
    >
      Unterricht aktualisieren
    </UButton>
  </div>
</template>
