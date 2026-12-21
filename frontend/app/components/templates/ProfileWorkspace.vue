<script setup lang="ts">
import { useRuntimeConfig } from '#app'
import { onScopeDispose, ref, shallowRef, watch } from 'vue'
import { RefreshCw } from 'lucide-vue-next'
import AsyncState from '~/components/molecules/AsyncState.vue'
import ProfileFileList from '~/components/molecules/ProfileFileList.vue'
import JobPreferences from '~/components/templates/JobPreferences.vue'
import { useInstallation } from '~/composables/useInstallation'
import ProfileUpload from '~/components/molecules/ProfileUpload.vue'
import ProfileTopicPicker from '~/components/molecules/ProfileTopicPicker.vue'
import ProfileEvidence from '~/components/organisms/ProfileEvidence.vue'
import { useProfileEvidence } from '~/composables/useProfileEvidence'
import { uploadProfileFile, uploadFailure } from '~/lib/profile-upload'
import ProfileEditor from '~/components/organisms/ProfileEditor.vue'
import ProfilePrivacy from '~/components/templates/ProfilePrivacy.vue'
import ProfileAvatar from '~/components/templates/ProfileAvatar.vue'
import Button from '~/components/ui/Button.vue'
import Badge from '~/components/ui/Badge.vue'
import Card from '~/components/ui/Card.vue'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import { downloadDocument } from '~/lib/document-download'
import {
  readProfile,
  readProfileRoles,
  hasProfileDocuments,
  readProfileFiles,
  readQualificationDirectory,
  selectExpertise,
  updateProfile,
  type Profile,
  type ProfileFields,
  type ProfileFile,
  type Qualification,
} from '~/lib/profile'

const client = usePortal()
const { session, permissions } = usePortalAuth()
const config = useRuntimeConfig().public
const evidence = useProfileEvidence()
const { state: proof } = evidence
const { capabilities } = useInstallation()
const roles = shallowRef<string[]>()
const rolesFailed = ref(false)
const uploading = ref('')
type Kind = ProfileFile['kind']
const uploadErrors = ref({ cv: '', certificate: '' })
const uploaded = ref({ cv: '', certificate: '' })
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
    !roles.value ||
    !hasProfileDocuments(roles.value) ||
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
const profile = shallowRef<Profile>()
const profileFailure = ref(false)
const qualifications = shallowRef<Qualification[]>()
const qualificationFailure = ref(false)
const topics = shallowRef<{ id: string; title: string }[]>([])
const editingTopics = ref(false)
const topicError = ref('')
const files = ref<Partial<Record<ProfileFile['kind'], ProfileFile[]>>>({})
const failed = ref({ cv: false, certificate: false })
const labels = { cv: 'Lebenslauf', certificate: 'Qualifikationsnachweise' }
const saving = ref(false)
const notice = ref('')
const error = ref('')
const downloading = ref('')
const downloadError = ref('')
let controller: AbortController | undefined
function clearNotice() {
  error.value = ''
  notice.value = ''
}

async function loadFiles(kind: ProfileFile['kind']) {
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
    const data = await readQualificationDirectory(client, session.value, signal, roles.value)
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

async function load() {
  controller?.abort()
  evidence.reset()
  topics.value = []
  editingTopics.value = false
  topicError.value = ''
  roles.value = undefined
  rolesFailed.value = false
  clearUpload('cv')
  clearUpload('certificate')
  uploading.value = ''
  controller = new AbortController()
  const { signal } = controller
  profile.value = undefined
  profileFailure.value = false
  files.value = {}
  qualifications.value = undefined
  saving.value = false
  downloading.value = ''
  clearNotice()
  if (!client || !session.value) {
    profileFailure.value = true
    return
  }
  try {
    const row = await readProfile(client, session.value, signal)
    if (signal.aborted) return
    profile.value = row
  } catch {
    if (!signal.aborted) profileFailure.value = true
    return
  }
  try {
    const current = await readProfileRoles(client, session.value, signal)
    if (signal.aborted) return
    roles.value = current
    if (hasProfileDocuments(current))
      await Promise.all([loadQualifications(), loadFiles('cv'), loadFiles('certificate')])
  } catch {
    if (!signal.aborted) rolesFailed.value = true
  }
}
watch(session, () => void load(), { immediate: true, flush: 'sync' })
onScopeDispose(() => controller?.abort())

async function save(fields: ProfileFields) {
  const signal = controller?.signal
  if (!signal || signal.aborted || saving.value || !profile.value || !client || !session.value) return
  saving.value = true
  clearNotice()
  try {
    const saved = await updateProfile(client, session.value, profile.value, fields, signal)
    if (signal.aborted) return
    profile.value = saved
    notice.value = 'Profil gespeichert.'
  } catch (reason) {
    if (signal.aborted) return
    const code = reason instanceof Error ? reason.message : ''
    error.value =
      code === 'profile_conflict'
        ? 'Dein Profil wurde inzwischen geändert. Sichere deinen Entwurf und lade den aktuellen Stand neu.'
        : code === 'profile_invalid'
          ? 'Prüfe deine Eingaben und die Zeitzone.'
          : 'Speichern nicht bestätigt. Bitte prüfe den aktuellen Stand.'
  } finally {
    if (!signal.aborted) saving.value = false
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
const date = new Intl.DateTimeFormat('de', { dateStyle: 'medium' })
function verification(row: Qualification) {
  if (!row.verified) return 'Nicht bestätigt'
  if (row.validUntil && Date.parse(row.validUntil) <= Date.now()) return 'Abgelaufen'
  return row.validUntil ? 'Bestätigt bis ' + date.format(new Date(row.validUntil)) : 'Bestätigt'
}
</script>

<template>
  <AsyncState v-if="profileFailure" state="unavailable" @retry="load" />
  <AsyncState v-else-if="!profile" state="loading" />
  <div v-else class="grid min-w-0 items-start gap-5 xl:grid-cols-[minmax(0,3fr)_minmax(0,2fr)]">
    <div class="grid min-w-0 gap-5">
      <Card class="min-w-0">
        <ProfileEditor
          :profile="profile"
          :busy="saving"
          :notice="notice"
          :error="error"
          @edit="clearNotice"
          @save="save"
          @reload="load"
        />
      </Card>
      <ProfileAvatar
        v-if="client && session && controller"
        :key="profile.id"
        :ctx="{ client, session, permissions, signal: controller.signal }"
      />
      <ProfilePrivacy
        v-if="client && session && controller"
        :key="profile.id + '-' + profile.phone"
        :ctx="{ client, session, permissions, signal: controller.signal }"
      />
    </div>
    <JobPreferences
      v-if="
        capabilities?.edition === 'internal' &&
        roles?.some((role) => role === 'lecturer' || role === 'senior_lecturer')
      "
    />
    <AsyncState v-if="rolesFailed" state="unavailable" @retry="load" />
    <AsyncState v-else-if="!roles" state="loading" />
    <div v-else-if="hasProfileDocuments(roles)" class="grid min-w-0 gap-5">
      <Card class="min-w-0 space-y-3">
        <h2 class="font-semibold">Qualifikationen</h2>
        <AsyncState v-if="qualificationFailure" state="unavailable" @retry="loadQualifications" />
        <AsyncState v-else-if="!qualifications" state="loading" />
        <p v-else-if="!qualifications.length" class="text-sm text-muted-foreground">
          Keine Qualifikationen hinterlegt.
        </p>
        <ul v-else class="divide-y">
          <li
            v-for="row in qualifications"
            :key="row.id"
            class="flex flex-wrap items-center justify-between gap-2 py-3 text-sm"
          >
            <span class="wrap-anywhere">{{ row.title }} {{ row.archived ? '(archiviert)' : '' }}</span>
            <Badge variant="outline">{{ verification(row) }}</Badge>
            <Button
              size="sm"
              variant="outline"
              :disabled="proof.busy || !!uploading || editingTopics"
              :aria-expanded="proof.topic === row.id"
              @click="evidence.open(proof.topic === row.id ? '' : row.id)"
            >
              {{ proof.topic === row.id ? 'Schließen' : 'Nachweis' }}
            </Button>
            <ProfileEvidence
              v-if="proof.topic === row.id"
              class="w-full"
              :review="proof.review"
              :archived="row.archived"
              :options="proof.options"
              :more="!!proof.cursor"
              :busy="proof.busy || !!uploading || editingTopics"
              :notice="proof.notice"
              :error="proof.error"
              @save="evidence.save"
              @load="evidence.more"
              @retry="evidence.open(row.id)"
              @remove="changeTopic(row.id, false)"
            />
          </li>
        </ul>
        <p v-if="topicError" class="text-sm text-danger" role="alert">{{ topicError }}</p>
        <Button v-if="topicError" variant="outline" size="sm" @click="retryTopics">Neu laden</Button>
        <ProfileTopicPicker
          v-else-if="qualifications && topics.length"
          :topics="topics"
          :busy="editingTopics || proof.busy || !!uploading"
          @select="changeTopic($event, true)"
        />
      </Card>
      <Card v-for="(label, kind) in labels" :key="kind" class="min-w-0 space-y-3">
        <header class="flex items-center justify-between gap-3">
          <h2 class="font-semibold">{{ label }}</h2>
          <Button
            size="icon"
            variant="ghost"
            :aria-label="label + ' aktualisieren'"
            :disabled="!files[kind] || !!downloading || !!uploading"
            @click="loadFiles(kind)"
          >
            <RefreshCw aria-hidden="true" />
          </Button>
        </header>
        <ProfileUpload
          :label="label"
          :disabled="!!uploading || proof.busy || (!files[kind] && !failed[kind])"
          :busy="uploading === kind"
          :error="uploadErrors[kind]"
          :notice="uploaded[kind]"
          @edit="clearUpload(kind)"
          @submit="(file, request) => upload(kind, file, request)"
        />
        <ProfileFileList
          :files="files[kind]"
          :failed="failed[kind]"
          :downloading="downloading"
          :download-error="downloadError"
          @download="download"
          @retry="loadFiles(kind)"
        />
      </Card>
    </div>
  </div>
</template>
