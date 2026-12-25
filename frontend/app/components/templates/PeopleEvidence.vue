<script setup lang="ts">
import { useRuntimeConfig } from '#app'
import { computed, defineAsyncComponent, ref, shallowRef, watch } from 'vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import PeopleEvidenceDetailsView from '~/components/molecules/PeopleEvidenceDetailsView.vue'
import ProfileUpload from '~/components/molecules/ProfileUpload.vue'
import PeopleEvidenceFileModals from '~/components/organisms/PeopleEvidenceFileModals.vue'
import PeopleQualifications from '~/components/templates/PeopleQualifications.vue'
import { usePeopleEvidenceFiles, type EvidenceFileKind } from '~/composables/people/usePeopleEvidenceFiles'
import type { ProfileDocumentRef } from '~/composables/people/usePersonProfileDocuments'
import { abortSignalAny } from '~/lib/abort-signal'
import { companyFailure } from '~/lib/company-directory'
import { deletionAccess } from '~/lib/entity-removal'
import type { Person } from '~/lib/people-directory'
import {
  certificateAllowed,
  delegatedTarget,
  managedFiles,
  personDetails,
  type PeopleContext,
  type PersonDetails,
} from '~/lib/people-details'
import type { ProfileFile } from '~/lib/profile'

const PermanentDeletionDialog = defineAsyncComponent(
  () => import('~/components/templates/PermanentDeletionDialog.vue'),
)

const props = defineProps<{
  ctx: PeopleContext
  person: Person
  hideHeading?: boolean
  hideDocuments?: boolean
  reloadKey?: number
}>()
const emit = defineEmits<{ loaded: [details: PersonDetails] }>()
const config = useRuntimeConfig().public

const labels: Record<EvidenceFileKind, string> = { cv: 'Lebenslauf', certificate: 'Zertifikate' }
const kinds = computed<EvidenceFileKind[]>(() =>
  certificateAllowed(props.ctx, props.person) ? ['cv', 'certificate'] : ['cv'],
)
const details = shallowRef<PersonDetails>()
const activeCtx = shallowRef<PeopleContext>()
const failure = ref<'unavailable' | 'denied'>()
const files = shallowRef<Partial<Record<EvidenceFileKind, ProfileFile[]>>>({})
const failed = ref({ cv: false, certificate: false })
const editable = ref(false)
const canPermanentDeleteDocument = ref(false)
const retry = ref(0)
let context: PeopleContext | undefined

const detailCertificates = computed<ProfileDocumentRef[]>(() => {
  const value = details.value
  if (!value || !('certificates' in value) || !Array.isArray(value.certificates)) return []
  const items: unknown[] = value.certificates
  return items.filter(
    (item): item is ProfileDocumentRef =>
      typeof item === 'object' &&
      item !== null &&
      'id' in item &&
      typeof item.id === 'string' &&
      'current_version_id' in item &&
      typeof item.current_version_id === 'string' &&
      'name' in item &&
      typeof item.name === 'string',
  )
})

function statusLabel(status: string) {
  if (status === 'quarantined' || status === 'scanning') return 'Wird geprüft'
  if (status === 'rejected') return 'Abgelehnt'
  return 'Nicht verfügbar'
}

async function refresh(kind: EvidenceFileKind) {
  const ctx = context
  if (!ctx || ctx.signal.aborted) return
  const nextFiles = { ...files.value }
  delete nextFiles[kind]
  files.value = nextFiles
  failed.value[kind] = false
  try {
    const rows = await managedFiles(ctx, props.person, kind)
    if (!ctx.signal.aborted) files.value = { ...files.value, [kind]: rows }
  } catch {
    if (!ctx.signal.aborted) failed.value[kind] = true
  }
}

const {
  removingFile,
  renamingFile,
  renameValue,
  renameError,
  renaming,
  archivingFile,
  archiveError,
  replacingFile,
  replaceError,
  sending,
  deleting,
  downloading,
  downloadError,
  errors,
  notices,
  canManageFile,
  resetFileActions,
  edit,
  upload,
  openRenameDialog,
  closeRenameDialog,
  submitRename,
  openReplaceDialog,
  closeReplaceDialog,
  openArchiveDialog,
  closeArchiveDialog,
  confirmArchive,
  openPermanentDelete,
  onDocumentDeleted,
  download,
} = usePeopleEvidenceFiles({
  getContext: () => context,
  getPerson: () => props.person,
  getConfig: () => config,
  getEditable: () => editable.value,
  getCanPermanentDelete: () => canPermanentDeleteDocument.value,
  refresh,
})

watch(
  [() => props.ctx, () => props.person, retry, () => props.reloadKey],
  async (_, __, cleanup) => {
    const ctrl = new AbortController()
    cleanup(() => ctrl.abort())
    const signal = abortSignalAny([props.ctx.signal, ctrl.signal])
    const ctx = { ...props.ctx, signal }
    context = ctx
    activeCtx.value = ctx
    details.value = undefined
    editable.value = false
    canPermanentDeleteDocument.value = false
    resetFileActions()
    failure.value = undefined
    files.value = {}
    try {
      if (props.person.account) {
        await Promise.all([
          refresh('cv'),
          certificateAllowed(ctx, props.person) && refresh('certificate'),
          delegatedTarget(ctx, props.person).then((allowed) => {
            if (!signal.aborted) editable.value = allowed
          }),
          ctx.roles.some((role) => role === 'admin' || role === 'owner') &&
            deletionAccess(ctx)
              .then((access) => {
                if (!signal.aborted)
                  canPermanentDeleteDocument.value = access.can_admin && access.kinds.includes('document')
              })
              .catch(() => {
                if (!signal.aborted) canPermanentDeleteDocument.value = false
              }),
        ])
      } else {
        const result = await personDetails(ctx, props.person.id)
        if (!signal.aborted) {
          details.value = result
          emit('loaded', result)
        }
      }
    } catch (error) {
      if (!signal.aborted) failure.value = companyFailure(error)
    }
  },
  { immediate: true },
)
</script>
<template>
  <section
    class="grid min-w-0 gap-4 bg-surface-muted/35 p-5 text-sm"
    :aria-label="'Details zu ' + (details?.display_name || person.display_name)"
  >
    <AsyncState v-if="failure" :state="failure" @retry="retry++" />
    <template v-if="person.account">
      <PeopleQualifications :ctx="ctx" :person="person" :editable="editable" />
      <div
        v-if="editable || ctx.permissions.includes('contracts.manage')"
        class="flex flex-wrap items-center justify-between gap-2"
      >
        <p v-if="editable">
          Uploads werden dem persönlichen Konto von
          <strong class="wrap-anywhere">{{ person.display_name }}</strong> zugeordnet.
        </p>
        <UButton
          v-if="ctx.permissions.includes('contracts.manage')"
          :to="'/admin/contracts?user=' + person.id"
          color="neutral"
          variant="outline"
          size="sm"
          icon="i-lucide-file-text"
          class="ms-auto min-h-11 lg:min-h-9 rounded-full"
        >
          Verträge verwalten
        </UButton>
      </div>
      <div class="grid min-w-0 gap-5 lg:grid-cols-2">
        <section v-for="kind in kinds" :key="kind" class="grid min-w-0 content-start gap-3">
          <h4 class="font-display font-semibold">{{ labels[kind] }}</h4>
          <ProfileUpload
            v-if="editable"
            :label="labels[kind]"
            :disabled="!!sending || !files[kind]"
            :busy="sending === kind && !replacingFile"
            :error="errors[kind]"
            :notice="notices[kind]"
            @edit="edit(kind)"
            @submit="(file, request) => upload(kind, file, request)"
          />
          <template v-else>
            <UAlert
              v-if="errors[kind]"
              color="error"
              variant="subtle"
              role="alert"
              :description="errors[kind]"
            />
            <UAlert
              v-if="notices[kind]"
              color="success"
              variant="subtle"
              role="status"
              :description="notices[kind]"
            />
          </template>
          <AsyncState v-if="failed[kind]" state="unavailable" @retry="refresh(kind)" />
          <AsyncState v-else-if="!files[kind]" state="loading" />
          <p v-else-if="!files[kind]?.length" class="text-sm text-muted">Keine Dateien hinterlegt.</p>
          <ul v-else class="divide-y divide-hairline rounded-xl border border-hairline bg-elevated px-3">
            <li v-for="file in files[kind]" :key="file.id" class="grid min-w-0 gap-2 py-3">
              <div class="flex min-w-0 items-start gap-2">
                <UIcon
                  name="i-lucide-file-text"
                  class="mt-0.5 size-4 shrink-0 text-muted"
                  aria-hidden="true"
                />
                <span class="min-w-0 flex-1 wrap-anywhere font-medium">{{ file.original_name }}</span>
                <UBadge
                  v-if="file.status !== 'clean' || !file.current_version_id"
                  color="neutral"
                  variant="soft"
                >
                  {{ statusLabel(file.status) }}
                </UBadge>
              </div>
              <div class="flex flex-wrap items-center gap-1.5">
                <UButton
                  v-if="file.status === 'clean' && file.current_version_id"
                  color="neutral"
                  variant="outline"
                  size="sm"
                  icon="i-lucide-download"
                  class="min-h-11 lg:min-h-9 rounded-full"
                  :aria-label="file.original_name + ' herunterladen'"
                  :disabled="!!downloading"
                  @click="download(file)"
                >
                  Herunterladen
                </UButton>
                <UButton
                  v-if="canManageFile(file)"
                  color="neutral"
                  variant="outline"
                  size="sm"
                  icon="i-lucide-pencil"
                  class="min-h-11 lg:min-h-9 rounded-full"
                  :aria-label="file.original_name + ' umbenennen'"
                  :disabled="!!renaming || !!deleting || !!sending"
                  @click="openRenameDialog(file)"
                >
                  Umbenennen
                </UButton>
                <UButton
                  v-if="editable"
                  color="neutral"
                  variant="outline"
                  size="sm"
                  icon="i-lucide-upload"
                  class="min-h-11 lg:min-h-9 rounded-full"
                  :aria-label="file.original_name + ' ersetzen oder neu hochladen'"
                  :disabled="!!sending || !!renaming || !!deleting"
                  @click="openReplaceDialog(file)"
                >
                  Ersetzen / Neu hochladen
                </UButton>
                <UButton
                  v-if="canManageFile(file)"
                  color="neutral"
                  variant="outline"
                  size="sm"
                  icon="i-lucide-archive"
                  class="min-h-11 lg:min-h-9 rounded-full"
                  :aria-label="file.original_name + ' archivieren'"
                  :disabled="!!deleting || !!renaming || !!downloading"
                  @click="openArchiveDialog(file)"
                >
                  Archivieren
                </UButton>
                <UButton
                  v-if="canPermanentDeleteDocument"
                  color="error"
                  variant="ghost"
                  size="sm"
                  icon="i-lucide-trash-2"
                  class="min-h-11 lg:min-h-9 rounded-full"
                  :aria-label="file.original_name + ' endgültig löschen'"
                  :disabled="!!deleting || !!renaming || !!downloading"
                  @click="openPermanentDelete(kind, file)"
                >
                  Endgültig löschen
                </UButton>
              </div>
              <p v-if="downloadError === file.id" class="text-sm text-danger" role="alert">
                Download fehlgeschlagen. Aktualisiere die Dateiliste und versuche es erneut.
              </p>
            </li>
          </ul>
        </section>
      </div>
      <PeopleEvidenceFileModals
        v-model:rename-value="renameValue"
        :labels="labels"
        :renaming-file="renamingFile"
        :rename-error="renameError"
        :renaming="renaming"
        :replacing-file="replacingFile"
        :replace-error="replaceError"
        :sending="sending"
        :archiving-file="archivingFile"
        :archive-error="archiveError"
        :deleting="deleting"
        @close-rename="closeRenameDialog"
        @submit-rename="submitRename"
        @close-replace="closeReplaceDialog"
        @clear-replace-error="replaceError = ''"
        @replace-upload="(file, request) => replacingFile && upload(replacingFile.kind, file, request, true)"
        @close-archive="closeArchiveDialog"
        @confirm-archive="confirmArchive"
      />
      <PermanentDeletionDialog
        v-if="activeCtx && removingFile"
        :open="!!removingFile"
        :ctx="activeCtx"
        kind="document"
        :target-id="removingFile.file.id"
        :target-label="removingFile.file.original_name"
        @update:open="
          (value) => {
            if (!value) removingFile = undefined
          }
        "
        @deleted="onDocumentDeleted"
      />
    </template>
    <PeopleEvidenceDetailsView
      v-else-if="details"
      :details="details"
      :fallback-name="person.display_name"
      :hide-heading="hideHeading"
      :hide-documents="hideDocuments"
      :certificates="detailCertificates"
      :downloading="downloading"
      :download-error="downloadError"
      @download="download"
    />
    <AsyncState v-else-if="!failure" state="loading" />
  </section>
</template>
