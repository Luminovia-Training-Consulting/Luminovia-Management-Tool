<script setup lang="ts">
import { computed, onScopeDispose, ref, shallowRef, watch } from 'vue'
import {
  importAssignmentReviews,
  uploadAssignmentSubmission,
  writeAssignment,
  type Change,
  type Projection,
  type ReviewImportRow,
  type Task,
} from '~/lib/course-assignments'
import type { CourseWorkspace, WorkspaceContext } from '~/lib/course-workspace'
import { downloadCourseDocument } from '~/lib/document-download'
import { learningSubmissionMaxBytes, uploadFailure } from '~/lib/document-upload'
import CourseAssignmentEditor from '~/components/organisms/CourseAssignmentEditor.vue'
import AssignmentGroups from '~/components/organisms/AssignmentGroups.vue'
import AssignmentDetailHeader from '~/components/molecules/AssignmentDetailHeader.vue'
import AssignmentLearnerInfo from '~/components/molecules/AssignmentLearnerInfo.vue'
import AssignmentSubmissionForm from '~/components/molecules/AssignmentSubmissionForm.vue'
import AssignmentReviewImport from '~/components/organisms/AssignmentReviewImport.vue'
import AssignmentAttemptList from '~/components/organisms/AssignmentAttemptList.vue'
import { abortSignalAny } from '~/lib/abort-signal'
import { safeRandomUuid } from '~/lib/random-uuid'

const props = defineProps<{
  ctx: WorkspaceContext
  room: CourseWorkspace
  projection: Projection
  detail: Task
  zone: string
  offset: number
  busy: boolean
  loading: boolean
  disabled?: boolean
  editorConflict: boolean
  resetKey: string
  describeError: (err: unknown) => string
}>()

const emit = defineEmits<{
  change: [item: Change]
  cancel: []
  reload: []
  'update:offset': [value: number]
  'update:busy': [value: boolean]
  notice: [message: string]
  error: [message: string]
}>()

const submission = shallowRef<{ file: File; key: string; version?: string }>()
const importPanel = ref<InstanceType<typeof AssignmentReviewImport>>()
const importError = ref('')
const importNotice = ref('')
let localBusy = false

const actionController = new AbortController()
onScopeDispose(() => {
  actionController.abort()
  if (localBusy) emit('update:busy', false)
})

const isStaff = computed(() => props.room.access.staff)
const isPlanningOnly = computed(
  () =>
    !props.room.academy && props.room.access.client && !props.room.access.staff && !props.room.access.learner,
)
const isLearnerView = computed(() => !isStaff.value && !isPlanningOnly.value)
const canManage = computed(() => Boolean(props.projection.can_manage && props.room.writable))
const roster = computed(() => props.room.roster ?? [])
const learnerRubric = computed(() => props.detail.teams[0]?.rubric ?? props.detail.rubric ?? [])
const showSubmitForm = computed(
  () =>
    !isPlanningOnly.value &&
    props.room.writable &&
    props.room.access.learner &&
    props.detail.can_submit &&
    props.detail.version === props.detail.published_version,
)

function scopedContext(signal: AbortSignal): WorkspaceContext {
  return {
    ...props.ctx,
    signal: abortSignalAny([props.ctx.signal, signal]),
  }
}

function setLocalBusy(next: boolean) {
  localBusy = next
  emit('update:busy', next)
}

watch(
  () => props.resetKey,
  () => {
    submission.value = undefined
    importError.value = ''
    importNotice.value = ''
  },
)

function selectSubmissionFile(file: File) {
  if (props.busy || props.disabled) return
  emit('error', '')
  emit('notice', '')
  submission.value = { file, key: safeRandomUuid() }
}

async function submitAttempt() {
  const pending = submission.value
  if (!pending || props.busy || props.disabled || !showSubmitForm.value) return
  setLocalBusy(true)
  emit('error', '')
  emit('notice', '')
  let uploading = false
  try {
    let version = pending.version
    if (!version) {
      uploading = true
      version = await uploadAssignmentSubmission(
        scopedContext(actionController.signal),
        props.room,
        props.detail.assignment_id,
        pending.file,
        pending.key,
      )
      if (actionController.signal.aborted) return
      submission.value = { ...pending, version }
      uploading = false
    }
    await writeAssignment(scopedContext(actionController.signal), props.room, props.projection, {
      action: 'submit',
      version,
    })
    if (actionController.signal.aborted) return
    submission.value = undefined
    emit('notice', 'Abgabe eingereicht.')
    emit('reload')
  } catch (err) {
    if (actionController.signal.aborted) return
    emit(
      'error',
      uploading ? uploadFailure(err, learningSubmissionMaxBytes / (1024 * 1024)) : props.describeError(err),
    )
  } finally {
    if (!actionController.signal.aborted) setLocalBusy(false)
  }
}

async function downloadAttempt(versionId: string | null, fileName: string) {
  if (!versionId || props.busy || props.disabled) return
  setLocalBusy(true)
  emit('error', '')
  try {
    await downloadCourseDocument({
      ...scopedContext(actionController.signal),
      courseDocument: { kind: 'participant_submission', id: props.room.id, version_id: versionId },
      name: fileName,
    })
  } catch {
    if (!actionController.signal.aborted)
      emit('error', 'Die Abgabedatei konnte nicht heruntergeladen werden.')
  } finally {
    if (!actionController.signal.aborted) setLocalBusy(false)
  }
}

async function runImport(rows: ReviewImportRow[]) {
  if (!rows.length || props.busy || props.disabled || !isStaff.value) return
  setLocalBusy(true)
  importError.value = ''
  importNotice.value = ''
  emit('error', '')
  try {
    const receipt = await importAssignmentReviews(
      scopedContext(actionController.signal),
      props.room,
      props.projection,
      rows,
    )
    if (actionController.signal.aborted) return
    importPanel.value?.clearRows()
    importNotice.value = `${receipt.imported} Bewertung(en) als Entwurf importiert.`
    emit('reload')
  } catch (err) {
    if (!actionController.signal.aborted) importError.value = props.describeError(err)
  } finally {
    if (!actionController.signal.aborted) setLocalBusy(false)
  }
}
</script>

<template>
  <AssignmentDetailHeader :detail="detail" :zone="zone" />

  <CourseAssignmentEditor
    v-if="canManage"
    :task="detail"
    :zone="zone"
    :disabled="busy || !!disabled"
    :conflict="editorConflict"
    @change="$emit('change', $event)"
    @cancel="$emit('cancel')"
    @reload="$emit('reload')"
  />

  <AssignmentGroups
    v-if="canManage && (isStaff || isPlanningOnly)"
    :task="detail"
    :zone="zone"
    :roster="roster"
    :staff="isStaff"
    :actor="ctx.session.user.id"
    :disabled="busy || !!disabled"
    @change="$emit('change', $event)"
  />

  <AssignmentLearnerInfo v-if="isLearnerView" :team="detail.teams[0]" :rubric="learnerRubric" />

  <AssignmentSubmissionForm
    :can-submit="showSubmitForm"
    :show-unavailable="isLearnerView && room.writable"
    :submission="submission"
    :disabled="busy || !!disabled"
    @select="selectSubmissionFile"
    @submit="submitAttempt"
  />

  <AssignmentReviewImport
    v-if="isStaff && canManage && detail.attempts.length"
    ref="importPanel"
    v-model:error="importError"
    v-model:notice="importNotice"
    :room-id="room.id"
    :task="detail"
    :actor-id="ctx.session.user.id"
    :disabled="busy || !!disabled"
    :reset-key="resetKey"
    @import="runImport"
  />

  <AssignmentAttemptList
    v-if="!isPlanningOnly"
    :attempts="detail.attempts"
    :zone="zone"
    :actor-id="ctx.session.user.id"
    :staff-can-manage="isStaff && canManage"
    :disabled="busy || !!disabled"
    :offset="offset"
    :pagination-disabled="busy || loading"
    @change="$emit('change', $event)"
    @download="downloadAttempt"
    @previous="$emit('update:offset', Math.max(0, offset - 25))"
    @next="$emit('update:offset', offset + 25)"
  />
</template>
