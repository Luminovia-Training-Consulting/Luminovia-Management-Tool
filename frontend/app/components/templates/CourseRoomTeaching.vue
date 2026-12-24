<script setup lang="ts">
import { defineAsyncComponent } from 'vue'
import { RefreshCw } from 'lucide-vue-next'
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
import Alert from '~/components/ui/Alert.vue'
import Button from '~/components/ui/Button.vue'
import Card from '~/components/ui/Card.vue'
import type { ClassroomChange, CourseWorkspace, WorkspaceContext } from '~/lib/course-workspace'

defineProps<{
  ctx?: WorkspaceContext
  workspace: CourseWorkspace
  run: string
  zone: string | null
  permissions: readonly string[]
  section?: 'teaching' | 'materials' | 'assignments' | 'submissions' | 'lti'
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
  <Alert v-if="busy" tone="info">Änderung wird gespeichert …</Alert>
  <Alert v-if="error" tone="destructive">{{ error }}</Alert>
  <Card v-if="workspace.academy && workspace.access.manager" accent="blue" class="min-w-0 rounded-2xl">
    <AcademyPlanning :room="workspace" :disabled="busy || locked" @reload="$emit('refresh')" />
  </Card>
  <Card
    v-if="workspace.academy && workspace.access.manager && workspace.writable"
    accent="peach"
    class="min-w-0 rounded-2xl"
  >
    <CourseSeriesRevision :run="run" :disabled="busy || locked" @changed="$emit('refresh')" />
  </Card>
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
  <Card v-if="workspace.registerSessions.length" accent="mint" class="min-w-0 rounded-2xl">
    <CourseAttendance
      :room="workspace"
      :zone="zone ?? workspace.zone ?? null"
      @download="$emit('download', $event)"
    />
  </Card>
  <div class="flex justify-start">
    <Button variant="tinted" shape="pill" :disabled="busy" @click="$emit('refresh')">
      <RefreshCw class="size-4" aria-hidden="true" />
      Unterricht aktualisieren
    </Button>
  </div>
</template>
