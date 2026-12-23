<script setup lang="ts">
import { useRuntimeConfig } from '#app'
import { computed, onScopeDispose, ref, shallowRef, watch } from 'vue'
import ProfileDocumentsCard from '~/components/organisms/ProfileDocumentsCard.vue'
import ProfileQualificationsCard from '~/components/organisms/ProfileQualificationsCard.vue'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import { useProfileEvidence } from '~/composables/useProfileEvidence'
import { downloadDocument } from '~/lib/document-download'
import {
  hasProfileDocuments,
  readProfileFiles,
  readQualificationDirectory,
  selectExpertise,
  type ProfileFile,
  type Qualification,
} from '~/lib/profile'
import { uploadFailure, uploadProfileFile } from '~/lib/profile-upload'

const props = defineProps<{ roles: string[] }>()
const hasTeachingRole = computed(() =>
  props.roles.some((role) => ['lecturer', 'senior_lecturer', 'admin', 'owner', 'management'].includes(role)),
)

const client = usePortal()
const { session } = usePortalAuth()
const config = useRuntimeConfig().public
const evidence = useProfileEvidence()
const { state: proof } = evidence

type Kind = ProfileFile['kind']
const labels: Record<Kind, string> = { cv: 'Lebenslauf', certificate: 'Qualifikationsnachweise' }
const uploading = ref('')
const uploadErrors = ref({ cv: '', certificate: '' })
const uploaded = ref({ cv: '', certificate: '' })
const qualifications = shallowRef<Qualification[]>()
const qualificationFailure = ref(false)
const topics = shallowRef<{ id: string; title: string }[]>([])
const editingTopics = ref(false)
const topicError = ref('')
const files = ref<Partial<Record<Kind, ProfileFile[]>>>({})
const failed = ref({ cv: false, certificate: false })
const downloading = ref('')
const downloadError = ref('')
let controller: AbortController | undefined

function clearUpload(kind: Kind) {
  uploadErrors.value[kind] = ''
  uploaded.value[kind] = ''
}

async function upload(kind: Kind, file: File, request: string) {
  const signal = controller?.signal
  if (
    !client ||
    !session.value ||
    !signal ||
    signal.aborted ||
    uploading.value ||
    !hasProfileDocuments(props.roles) ||
    proof.busy
  )
    return
  clearUpload(kind)
  uploading.value = kind
  try {
    await uploadProfileFile(client, session.value, config, kind, file, request, signal)
    if (signal.aborted) return
    uploaded.value[kind] = file.name + ' wurde geprüft und hochgeladen.'
    await loadFiles(kind)
    if (!signal.aborted && kind === 'certificate' && proof.topic) await evidence.open(proof.topic)
  } catch (cause) {
    if (!signal.aborted) uploadErrors.value[kind] = uploadFailure(cause)
  } finally {
    if (!signal.aborted) uploading.value = ''
  }
}

async function loadFiles(kind: Kind) {
  const signal = controller?.signal
  if (!client || !session.value || !signal || signal.aborted) return
  failed.value[kind] = false
  delete files.value[kind]
  if (downloadError.value) downloadError.value = ''
  try {
    const rows = await readProfileFiles(client, session.value, kind, signal)
    if (!signal.aborted) files.value[kind] = rows
  } catch {
    if (!signal.aborted) failed.value[kind] = true
  }
}

async function loadQualifications() {
  const signal = controller?.signal
  if (!client || !session.value || !signal || signal.aborted) return
  qualificationFailure.value = false
  qualifications.value = undefined
  try {
    const data = await readQualificationDirectory(client, session.value, signal, props.roles)
    if (!signal.aborted) {
      qualifications.value = data.rows
      topics.value = data.options
    }
  } catch {
    if (!signal.aborted) qualificationFailure.value = true
  }
}

function retryTopics() {
  topicError.value = ''
  evidence.reset()
  void loadQualifications()
}

async function changeTopic(id: string, selected: boolean) {
  const signal = controller?.signal
  if (
    !signal ||
    signal.aborted ||
    !client ||
    !session.value ||
    editingTopics.value ||
    proof.busy ||
    uploading.value
  )
    return
  if (!(selected ? topics.value : qualifications.value)?.some((row) => row.id === id)) return
  editingTopics.value = true
  topicError.value = ''
  evidence.reset()
  try {
    await selectExpertise(client, session.value, id, selected, signal)
    if (!signal.aborted) await loadQualifications()
  } catch {
    if (!signal.aborted) topicError.value = 'Änderung nicht bestätigt. Bitte lade die Qualifikationen neu.'
  } finally {
    if (!signal.aborted) editingTopics.value = false
  }
}

async function download(file: ProfileFile) {
  const signal = controller?.signal
  if (
    !signal ||
    signal.aborted ||
    !client ||
    !session.value ||
    downloading.value ||
    file.owner_id !== session.value.user.id ||
    file.status !== 'clean' ||
    !file.current_version_id
  )
    return
  downloadError.value = ''
  downloading.value = file.id
  try {
    await downloadDocument({
      client,
      session: session.value,
      config,
      signal,
      documentId: file.id,
      expectedVersionId: file.current_version_id,
      ownerId: file.owner_id,
    })
  } catch {
    if (!signal.aborted) downloadError.value = file.id
  } finally {
    if (!signal.aborted) downloading.value = ''
  }
}

function init() {
  controller?.abort()
  evidence.reset()
  topics.value = []
  editingTopics.value = false
  topicError.value = ''
  clearUpload('cv')
  clearUpload('certificate')
  uploading.value = ''
  files.value = {}
  failed.value = { cv: false, certificate: false }
  qualifications.value = undefined
  qualificationFailure.value = false
  downloading.value = ''
  downloadError.value = ''
  controller = new AbortController()
  if (client && session.value && hasProfileDocuments(props.roles)) {
    const tasks = [loadFiles('cv'), loadFiles('certificate')]
    if (hasTeachingRole.value) tasks.push(loadQualifications())
    void Promise.all(tasks)
  }
}

watch([session, () => props.roles], init, { immediate: true, flush: 'sync' })
onScopeDispose(() => controller?.abort())
</script>

<template>
  <div class="grid min-w-0 gap-5">
    <ProfileQualificationsCard
      v-if="hasTeachingRole"
      :qualifications="qualifications"
      :failed="qualificationFailure"
      :topics="topics"
      :editing-topics="editingTopics"
      :topic-error="topicError"
      :uploading="!!uploading"
      :proof-topic="proof.topic"
      :proof-review="proof.review"
      :proof-options="proof.options"
      :proof-more="!!proof.cursor"
      :proof-busy="proof.busy"
      :proof-notice="proof.notice"
      :proof-error="proof.error"
      @retry="loadQualifications"
      @open-evidence="evidence.open"
      @save-evidence="evidence.save"
      @load-evidence="evidence.more"
      @retry-evidence="evidence.open"
      @remove-topic="changeTopic($event, false)"
      @select-topic="changeTopic($event, true)"
      @retry-topics="retryTopics"
    />
    <ProfileDocumentsCard
      v-for="(label, kind) in labels"
      :key="kind"
      :label="label"
      :accent="kind === 'cv' ? 'peach' : 'mint'"
      :files="files[kind]"
      :failed="failed[kind]"
      :refresh-disabled="!files[kind] || !!downloading || !!uploading"
      :upload-disabled="!!uploading || proof.busy || (!files[kind] && !failed[kind])"
      :busy="uploading === kind"
      :upload-error="uploadErrors[kind]"
      :upload-notice="uploaded[kind]"
      :downloading="downloading"
      :download-error="downloadError"
      @refresh="loadFiles(kind)"
      @clear-upload="clearUpload(kind)"
      @upload="(file, request) => upload(kind, file, request)"
      @download="download"
    />
  </div>
</template>
