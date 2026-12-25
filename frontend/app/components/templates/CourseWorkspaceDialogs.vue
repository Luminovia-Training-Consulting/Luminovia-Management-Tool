<script setup lang="ts">
import { defineAsyncComponent } from 'vue'
import CourseWorkspaceArchiveModal from '~/components/organisms/CourseWorkspaceArchiveModal.vue'
import type { CourseDetail, CourseOrder } from '~/lib/course-library'
import type { DeletionContext } from '~/lib/entity-removal'

const JobDirectEditDialog = defineAsyncComponent(
  () => import('~/components/templates/JobDirectEditDialog.vue'),
)
const PermanentDeletionDialog = defineAsyncComponent(
  () => import('~/components/templates/PermanentDeletionDialog.vue'),
)
const CourseReuseDialog = defineAsyncComponent(() => import('~/components/templates/CourseReuseDialog.vue'))

defineProps<{
  directEditTarget?: CourseOrder
  archiveTarget?: CourseOrder
  deleteTarget?: CourseOrder
  reuseCourse?: CourseDetail
  deletionCtx?: DeletionContext
  jobActionBusy: boolean
}>()

const emit = defineEmits<{
  closeEdit: []
  jobEdited: []
  closeArchive: []
  confirmArchive: []
  closeDelete: []
  jobDeleted: []
  closeReuse: []
  courseReused: [courseRunId: string]
}>()
</script>

<template>
  <JobDirectEditDialog
    v-if="directEditTarget"
    :open="!!directEditTarget"
    :job-id="directEditTarget.id"
    :job-title="directEditTarget.title"
    @update:open="!$event && emit('closeEdit')"
    @saved="emit('jobEdited')"
  />
  <CourseWorkspaceArchiveModal
    :open="!!archiveTarget"
    :title="archiveTarget?.title"
    :busy="jobActionBusy"
    @close="emit('closeArchive')"
    @confirm="emit('confirmArchive')"
  />
  <PermanentDeletionDialog
    v-if="deleteTarget && deletionCtx"
    :open="!!deleteTarget"
    :ctx="deletionCtx"
    kind="job"
    :target-id="deleteTarget.id"
    :target-label="deleteTarget.title"
    @update:open="!$event && emit('closeDelete')"
    @deleted="emit('jobDeleted')"
  />
  <CourseReuseDialog
    v-if="reuseCourse"
    :open="!!reuseCourse"
    :course="reuseCourse"
    @update:open="!$event && emit('closeReuse')"
    @created="emit('courseReused', $event)"
  />
</template>
