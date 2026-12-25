<script setup lang="ts">
import { useRuntimeConfig } from '#app'
import { computed, onScopeDispose, ref, shallowRef, watch } from 'vue'
import PdfPreviewFrame from '~/components/molecules/PdfPreviewFrame.vue'
import ProfileDocumentsCard from '~/components/organisms/ProfileDocumentsCard.vue'
import ProfileQualificationsCard from '~/components/organisms/ProfileQualificationsCard.vue'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import { useProfileEvidence } from '~/composables/useProfileEvidence'
import { abortSignalAny } from '~/lib/abort-signal'
import { downloadDocument, readDocument } from '~/lib/document-download'
import {
  hasProfileDocuments,
  readProfileFiles,
  readQualificationDirectory,
  selectExpertise,
  type ProfileFile,
  type Qualification,
} from '~/lib/profile'
import { uploadFailure, uploadProfileFile } from '~/lib/profile-upload'
import { invalidateDomainQueries } from '~/lib/query-client'
import { scopedRpc } from '~/lib/scoped-rpc'

const props = defineProps<{ roles: string[] }>()
const emit = defineEmits<{ 'open-history': [topicId: string] }>()
const hasTeachingRole = computed(() =>
  props.roles.some((role) => ['lecturer', 'senior_lecturer', 'admin', 'owner', 'management'].includes(role)),
)

const client = usePortal()
const { session, permissions } = usePortalAuth()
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
const pendingDelete = shallowRef<ProfileFile>()
const deleting = ref('')
const deleteError = ref('')
const deleteNotice = ref('')
const previewOpen = ref(false)
const previewFile = shallowRef<ProfileFile>()
const previewTitle = ref('')
const previewUrl = ref('')
const previewImage = ref('')
const previewBusy = ref(false)
const previewError = ref('')
let controller: AbortController | undefined
let previewController: AbortController | undefined

function previewMime(name: string): string | null {
  const ext = name.toLowerCase().match(/\.[a-z0-9]+$/)?.[0] ?? ''
  if (ext === '.pdf') return 'application/pdf'
  if (ext === '.png') return 'image/png'
  if (ext === '.jpg' || ext === '.jpeg') return 'image/jpeg'
  if (ext === '.webp') return 'image/webp'
  if (ext === '.gif') return 'image/gif'
  return null
}

const previewableFiles = computed(() => {
  const all = [...(files.value.cv ?? []), ...(files.value.certificate ?? [])]
  return all.filter(
    (file) =>
      file.status === 'clean' && Boolean(file.current_version_id) && Boolean(previewMime(file.original_name)),
  )
})

function revokePreview() {
  if (previewUrl.value) {
    URL.revokeObjectURL(previewUrl.value)
    previewUrl.value = ''
  }
  if (previewImage.value) {
    URL.revokeObjectURL(previewImage.value)
    previewImage.value = ''
  }
}

async function openPreview(file: ProfileFile) {
  if (!client || !session.value || !file.current_version_id || file.owner_id !== session.value.user.id) return
  const mime = previewMime(file.original_name)
  if (!mime) return
  previewController?.abort()
  const ctrl = new AbortController()
  previewController = ctrl
  revokePreview()
  previewFile.value = file
  previewTitle.value = file.original_name
  previewError.value = ''
  previewBusy.value = true
  previewOpen.value = true
  try {
    const signal = abortSignalAny([controller?.signal, ctrl.signal])
    const bytes = await readDocument({
      client,
      session: session.value,
      config,
      signal,
      documentId: file.id,
      expectedVersionId: file.current_version_id,
      ownerId: file.owner_id,
    })
    if (ctrl.signal.aborted) return
    if (mime === 'application/pdf') {
      const header = await bytes.slice(0, 5).text()
      if (ctrl.signal.aborted) return
      if (header !== '%PDF-') {
        previewError.value = 'Die Datei ist keine gültige PDF-Vorschau.'
        return
      }
      previewUrl.value = URL.createObjectURL(bytes.slice(0, bytes.size, 'application/pdf'))
    } else {
      previewImage.value = URL.createObjectURL(bytes.slice(0, bytes.size, mime))
    }
  } catch {
    if (!ctrl.signal.aborted) previewError.value = 'Die Vorschau konnte nicht geladen werden.'
  } finally {
    if (previewController === ctrl) {
      previewController = undefined
      if (!ctrl.signal.aborted) previewBusy.value = false
    }
  }
}

function closePreview(open: boolean) {
  previewOpen.value = open
  if (!open) {
    previewController?.abort()
    previewController = undefined
    previewBusy.value = false
    previewFile.value = undefined
    revokePreview()
  }
}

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
    invalidateDomainQueries('files:discovery')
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

async function confirmDeleteFile() {
  const target = pendingDelete.value
  const signal = controller?.signal
  if (!target || !client || !session.value || !signal || signal.aborted || deleting.value) return
  if (target.owner_id !== session.value.user.id) return
  deleting.value = target.id
  deleteError.value = ''
  deleteNotice.value = ''
  try {
    await scopedRpc(
      { client, session: session.value, permissions: permissions.value, signal },
      'rename_document',
      { p_id: target.id, p_name: target.original_name, p_delete: true },
    )
    if (signal.aborted) return
    invalidateDomainQueries('files:discovery')
    pendingDelete.value = undefined
    deleteNotice.value = `„${target.original_name}“ wurde archiviert.`
    await loadFiles(target.kind)
    if (!signal.aborted && target.kind === 'certificate' && proof.topic) await evidence.open(proof.topic)
  } catch {
    if (!signal.aborted) deleteError.value = `„${target.original_name}“ konnte nicht gelöscht werden.`
  } finally {
    if (!signal.aborted) deleting.value = ''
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
  previewController?.abort()
  revokePreview()
  previewOpen.value = false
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
  pendingDelete.value = undefined
  deleting.value = ''
  deleteError.value = ''
  deleteNotice.value = ''
  controller = new AbortController()
  if (client && session.value && hasProfileDocuments(props.roles)) {
    const tasks = [loadFiles('cv'), loadFiles('certificate')]
    if (hasTeachingRole.value) tasks.push(loadQualifications())
    void Promise.all(tasks)
  }
}

watch([() => session.value?.user.id, () => props.roles], init, { immediate: true, flush: 'sync' })
onScopeDispose(() => {
  controller?.abort()
  previewController?.abort()
  revokePreview()
})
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
      :show-history="true"
      @retry="loadQualifications"
      @open-evidence="evidence.open"
      @save-evidence="evidence.save"
      @load-evidence="evidence.more"
      @retry-evidence="evidence.open"
      @remove-topic="changeTopic($event, false)"
      @select-topic="changeTopic($event, true)"
      @retry-topics="retryTopics"
      @open-history="emit('open-history', $event)"
    />
    <UAlert v-if="deleteNotice" role="status" color="success" variant="subtle">
      <template #description>
        {{ deleteNotice }}
        <NuxtLink to="/files" class="ms-1 underline underline-offset-2">Zum Dateiarchiv</NuxtLink>
      </template>
    </UAlert>
    <UAlert
      v-if="deleteError && !pendingDelete"
      role="alert"
      color="error"
      variant="subtle"
      :title="deleteError"
    />
    <ProfileDocumentsCard
      v-for="(label, kind) in labels"
      :key="kind"
      :label="label"
      :accent="kind === 'cv' ? 'peach' : 'mint'"
      :files="files[kind]"
      :failed="failed[kind]"
      :refresh-disabled="!files[kind] || !!downloading || !!uploading || !!deleting"
      :upload-disabled="!!uploading || proof.busy || !!deleting || (!files[kind] && !failed[kind])"
      :busy="uploading === kind"
      :upload-error="uploadErrors[kind]"
      :upload-notice="uploaded[kind]"
      :downloading="downloading"
      :download-error="downloadError"
      :deletable="true"
      :deleting="deleting"
      @refresh="loadFiles(kind)"
      @clear-upload="clearUpload(kind)"
      @upload="(file, request) => upload(kind, file, request)"
      @download="download"
      @remove="
        (file) => {
          deleteError = ''
          pendingDelete = file
        }
      "
    />
    <div
      v-if="previewableFiles.length"
      class="flex flex-wrap items-center gap-2 rounded-2xl border border-hairline/80 bg-surface-muted/35 p-3 text-sm"
    >
      <UIcon name="i-lucide-file-text" class="size-4 shrink-0 text-muted" aria-hidden="true" />
      <span class="text-xs font-medium text-muted">Schnellvorschau:</span>
      <UButton
        v-for="file in previewableFiles"
        :key="'prev-' + file.id"
        type="button"
        size="sm"
        color="neutral"
        variant="outline"
        icon="i-lucide-eye"
        class="rounded-full"
        @click="openPreview(file)"
      >
        {{ file.original_name }}
      </UButton>
    </div>
    <p class="text-xs text-muted">
      Entfernte persönliche Dokumente können im
      <NuxtLink to="/files" class="underline underline-offset-2">Dateiarchiv unter Dateien</NuxtLink>
      wiederhergestellt werden.
    </p>
    <UModal
      :open="previewOpen"
      :title="previewTitle || 'Vorschau'"
      description="Dokumentvorschau der ausgewählten Datei."
      :ui="{ content: 'max-h-[min(92dvh,56rem)] w-[min(72rem,calc(100%-2rem))] max-w-none' }"
      @update:open="closePreview"
    >
      <template #body>
        <div v-if="previewOpen" class="grid gap-3">
          <UAlert v-if="previewError" role="alert" color="error" variant="subtle" :title="previewError" />
          <p v-else-if="previewBusy" role="status" class="py-12 text-center text-sm text-muted">
            Vorschau wird geladen …
          </p>
          <div
            v-else-if="previewImage"
            class="flex justify-center rounded-xl border border-hairline bg-surface-muted/40 p-3"
          >
            <img
              :src="previewImage"
              :alt="previewTitle"
              class="max-h-[70dvh] max-w-full rounded-md object-contain"
            />
          </div>
          <PdfPreviewFrame
            v-else-if="previewUrl"
            :src="previewUrl"
            :title="previewTitle"
            download-label="PDF herunterladen"
            fallback-message="Dein Browser unterstützt keine eingebettete PDF-Vorschau. Bitte lade die Datei herunter."
            height-class="h-[72dvh]"
            @download="previewFile && download(previewFile)"
          />
        </div>
      </template>
      <template #footer>
        <div class="flex w-full justify-end">
          <UButton color="primary" variant="solid" @click="closePreview(false)">Schließen</UButton>
        </div>
      </template>
    </UModal>
    <UModal
      :open="!!pendingDelete"
      title="Dokument archivieren?"
      :description="
        pendingDelete
          ? `Möchtest du „${pendingDelete.original_name}“ ins Dateiarchiv verschieben?`
          : 'Dokument ins Dateiarchiv verschieben.'
      "
      :dismissible="!deleting"
      @update:open="!deleting && !$event && (pendingDelete = undefined)"
    >
      <template v-if="deleteError" #body>
        <UAlert role="alert" color="error" variant="subtle" :title="deleteError" />
      </template>
      <template #footer>
        <div class="flex w-full flex-wrap justify-end gap-2">
          <UButton
            color="neutral"
            variant="outline"
            class="rounded-full"
            :disabled="!!deleting"
            @click="pendingDelete = undefined"
          >
            Abbrechen
          </UButton>
          <UButton
            color="error"
            variant="solid"
            class="rounded-full"
            :disabled="!!deleting"
            @click="confirmDeleteFile"
          >
            {{ deleting ? 'Wird archiviert …' : 'Archivieren bestätigen' }}
          </UButton>
        </div>
      </template>
    </UModal>
  </div>
</template>
