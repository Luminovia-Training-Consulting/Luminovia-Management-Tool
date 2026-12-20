<script setup lang="ts">
import { useRuntimeConfig } from '#app'
import { onScopeDispose, ref, shallowRef, watch } from 'vue'
import { RefreshCw } from 'lucide-vue-next'
import AsyncState from '~/components/molecules/AsyncState.vue'
import ProfileFileList from '~/components/molecules/ProfileFileList.vue'
import ProfileEditor from '~/components/organisms/ProfileEditor.vue'
import Button from '~/components/ui/Button.vue'
import Badge from '~/components/ui/Badge.vue'
import Card from '~/components/ui/Card.vue'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import { downloadDocument } from '~/lib/document-download'
import {
  readProfile,
  readProfileFiles,
  readQualifications,
  updateProfile,
  type Profile,
  type ProfileFields,
  type ProfileFile,
  type Qualification,
} from '~/lib/profile'

const client = usePortal()
const { session } = usePortalAuth()
const config = useRuntimeConfig().public
const profile = shallowRef<Profile>()
const profileFailure = ref(false)
const qualifications = shallowRef<Qualification[]>()
const qualificationFailure = ref(false)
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
    const rows = await readQualifications(client, session.value, signal)
    if (!signal.aborted) qualifications.value = rows
  } catch {
    if (!signal.aborted) qualificationFailure.value = true
  }
}

async function load() {
  controller?.abort()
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
  await Promise.all([loadQualifications(), loadFiles('cv')])
  if (!signal.aborted) await loadFiles('certificate')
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
    <div class="grid min-w-0 gap-5">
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
          </li>
        </ul>
      </Card>
      <Card v-for="(label, kind) in labels" :key="kind" class="min-w-0 space-y-3">
        <header class="flex items-center justify-between gap-3">
          <h2 class="font-semibold">{{ label }}</h2>
          <Button
            size="icon"
            variant="ghost"
            :aria-label="label + ' aktualisieren'"
            :disabled="!files[kind] || !!downloading"
            @click="loadFiles(kind)"
          >
            <RefreshCw aria-hidden="true" />
          </Button>
        </header>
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
