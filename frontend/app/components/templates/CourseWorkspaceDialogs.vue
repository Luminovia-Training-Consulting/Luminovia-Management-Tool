<script setup lang="ts">
import { defineAsyncComponent } from 'vue'
import CourseWorkspaceArchiveModal from '~/components/organisms/CourseWorkspaceArchiveModal.vue'
import type { CourseOrder } from '~/lib/course-library'
import type { DeletionContext } from '~/lib/entity-removal'

const JobDirectEditDialog = defineAsyncComponent(
  () => import('~/components/templates/JobDirectEditDialog.vue'),
)
const PermanentDeletionDialog = defineAsyncComponent(
  () => import('~/components/templates/PermanentDeletionDialog.vue'),
)

defineProps<{
  directEditTarget?: CourseOrder
  archiveTarget?: CourseOrder
  deleteTarget?: CourseOrder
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
</template>
