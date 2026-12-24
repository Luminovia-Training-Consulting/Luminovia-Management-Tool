<script setup lang="ts">
import { useRuntimeConfig } from '#app'
import { computed, defineAsyncComponent, ref, shallowRef, watch } from 'vue'
import { Archive, Download, FileText, Pencil, Trash2, Upload } from 'lucide-vue-next'
import AsyncState from '~/components/molecules/AsyncState.vue'
import ProfileUpload from '~/components/molecules/ProfileUpload.vue'
import PeopleQualifications from '~/components/templates/PeopleQualifications.vue'
const PermanentDeletionDialog = defineAsyncComponent(
  () => import('~/components/templates/PermanentDeletionDialog.vue'),
)
import Alert from '~/components/ui/Alert.vue'
import Badge from '~/components/ui/Badge.vue'
import Button from '~/components/ui/Button.vue'
import Dialog from '~/components/ui/Dialog.vue'
import Input from '~/components/ui/Input.vue'
import Label from '~/components/ui/Label.vue'
import type { Person } from '~/lib/people-directory'
import type { ProfileFile } from '~/lib/profile'
import {
  personDetails,
  delegatedTarget,
  certificateAllowed,
  managedFiles,
  delegatedUpload,
  type PeopleContext,
  type PersonDetails,
} from '~/lib/people-details'
import { downloadDocument } from '~/lib/document-download'
import { uploadFailure } from '~/lib/document-upload'
import { companyFailure } from '~/lib/company-directory'
import { deletionAccess } from '~/lib/entity-removal'
import { canManageLecturerFile, renameManagedProfileFile, validateDocumentName } from '~/lib/files'

const props = defineProps<{
  ctx: PeopleContext
  person: Person
  hideHeading?: boolean
  hideDocuments?: boolean
  reloadKey?: number
}>()
const emit = defineEmits<{ loaded: [details: PersonDetails] }>()
const config = useRuntimeConfig().public
type Kind = ProfileFile['kind']
type ProfileDocumentRef = { id: string; current_version_id: string; name: string }

const labels: Record<Kind, string> = { cv: 'Lebenslauf', certificate: 'Zertifikate' }
const kinds = computed<Kind[]>(() =>
  certificateAllowed(props.ctx, props.person) ? ['cv', 'certificate'] : ['cv'],
)
const details = shallowRef<PersonDetails>()
const activeCtx = shallowRef<PeopleContext>()
const failure = ref<'unavailable' | 'denied'>()
const files = shallowRef<Partial<Record<Kind, ProfileFile[]>>>({})
const failed = ref({ cv: false, certificate: false })
const editable = ref(false)
const canPermanentDeleteDocument = ref(false)
const removingFile = shallowRef<{ file: ProfileFile; kind: Kind }>()
const renamingFile = shallowRef<ProfileFile>()
const renameValue = ref('')
const renameError = ref('')
const renaming = ref('')
const archivingFile = shallowRef<ProfileFile>()
const archiveError = ref('')
const replacingFile = shallowRef<ProfileFile>()
const replaceError = ref('')
const retry = ref(0)
const sending = ref('')
const deleting = ref('')
const downloading = ref('')
const downloadError = ref('')
const errors = ref({ cv: '', certificate: '' })
const notices = ref({ cv: '', certificate: '' })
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

function canManageFile(file: ProfileFile) {
  const ctx = activeCtx.value
  if (!ctx || !editable.value) return false
  return certificateAllowed(ctx, props.person) && canManageLecturerFile(ctx, file)
}

async function refresh(kind: Kind) {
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

watch(
  [() => props.ctx, () => props.person, retry, () => props.reloadKey],
  async (_, __, cleanup) => {
    const ctrl = new AbortController()
    cleanup(() => ctrl.abort())
    const signal = AbortSignal.any([props.ctx.signal, ctrl.signal])
    const ctx = { ...props.ctx, signal }
    context = ctx
    activeCtx.value = ctx
    details.value = undefined
    editable.value = false
    canPermanentDeleteDocument.value = false
    removingFile.value = undefined
    renamingFile.value = undefined
    renameValue.value = ''
    renameError.value = ''
    renaming.value = ''
    archivingFile.value = undefined
    archiveError.value = ''
    replacingFile.value = undefined
    replaceError.value = ''
    failure.value = undefined
    files.value = {}
    sending.value = deleting.value = downloading.value = downloadError.value = ''
    errors.value = { cv: '', certificate: '' }
    notices.value = { cv: '', certificate: '' }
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

function edit(kind: Kind) {
  errors.value[kind] = ''
  notices.value[kind] = ''
}

async function upload(kind: Kind, file: File, request: string, fromReplaceDialog = false) {
  const ctx = context
  if (!ctx || ctx.signal.aborted || !editable.value || sending.value) return
  sending.value = kind
  if (fromReplaceDialog) replaceError.value = ''
  else edit(kind)
  try {
    await delegatedUpload(ctx, props.person, kind, file, request, config)
    if (ctx.signal.aborted) return
    notices.value[kind] = fromReplaceDialog
      ? file.name + ' wurde neu hochgeladen. Die bisherige Datei kann bei Bedarf archiviert werden.'
      : file.name + ' wurde dem Konto zugeordnet.'
    if (fromReplaceDialog) replacingFile.value = undefined
    await refresh(kind)
  } catch (error) {
    if (!ctx.signal.aborted) {
      const message = uploadFailure(error)
      if (fromReplaceDialog) replaceError.value = message
      else errors.value[kind] = message
    }
  } finally {
    if (!ctx.signal.aborted) sending.value = ''
  }
}

function openRenameDialog(file: ProfileFile) {
  if (!canManageFile(file) || renaming.value || deleting.value || sending.value) return
  edit(file.kind)
  renameValue.value = file.original_name
  renameError.value = ''
  renamingFile.value = file
}

function closeRenameDialog(open: boolean) {
  if (!open && !renaming.value) {
    renamingFile.value = undefined
    renameError.value = ''
  }
}

async function submitRename() {
  const ctx = context
  const target = renamingFile.value
  if (!ctx || ctx.signal.aborted || !target || renaming.value || !canManageFile(target)) return
  renameError.value = ''
  let validatedName: string
  try {
    validatedName = validateDocumentName(renameValue.value)
  } catch {
    renameError.value = 'Gib einen gültigen Dateinamen (1–200 Zeichen, ohne Schrägstriche) ein.'
    return
  }
  renaming.value = target.id
  try {
    await renameManagedProfileFile(ctx, target, validatedName, false)
    if (ctx.signal.aborted) return
    renamingFile.value = undefined
    notices.value[target.kind] = validatedName + ' wurde umbenannt.'
    await refresh(target.kind)
  } catch (error) {
    if (!ctx.signal.aborted) {
      renameError.value =
        error instanceof Error && error.message === 'changed'
          ? 'Die Datei wurde zwischenzeitlich geändert. Bitte aktualisiere die Dateiliste.'
          : 'Dokument konnte nicht umbenannt werden.'
    }
  } finally {
    if (!ctx.signal.aborted) renaming.value = ''
  }
}

function openReplaceDialog(file: ProfileFile) {
  if (!editable.value || sending.value) return
  edit(file.kind)
  replaceError.value = ''
  replacingFile.value = file
}

function closeReplaceDialog(open: boolean) {
  if (!open && !sending.value) {
    replacingFile.value = undefined
    replaceError.value = ''
  }
}

function openArchiveDialog(file: ProfileFile) {
  if (!canManageFile(file) || deleting.value || renaming.value) return
  edit(file.kind)
  archiveError.value = ''
  archivingFile.value = file
}

function closeArchiveDialog(open: boolean) {
  if (!open && !deleting.value) {
    archivingFile.value = undefined
    archiveError.value = ''
  }
}

async function confirmArchive() {
  const ctx = context
  const target = archivingFile.value
  if (!ctx || ctx.signal.aborted || !target || deleting.value || !canManageFile(target)) return
  archiveError.value = ''
  deleting.value = target.id
  try {
    await renameManagedProfileFile(ctx, target, target.original_name, true)
    if (ctx.signal.aborted) return
    archivingFile.value = undefined
    notices.value[target.kind] = target.original_name + ' wurde archiviert.'
    await refresh(target.kind)
  } catch (error) {
    if (!ctx.signal.aborted) {
      archiveError.value =
        error instanceof Error && error.message === 'changed'
          ? 'Die Datei wurde zwischenzeitlich geändert. Bitte aktualisiere die Dateiliste.'
          : 'Dokument konnte nicht archiviert werden.'
    }
  } finally {
    if (!ctx.signal.aborted) deleting.value = ''
  }
}

function openPermanentDelete(kind: Kind, file: ProfileFile) {
  if (!canPermanentDeleteDocument.value || deleting.value) return
  edit(kind)
  removingFile.value = { file, kind }
}

async function onDocumentDeleted() {
  const target = removingFile.value
  removingFile.value = undefined
  if (!target) return
  notices.value[target.kind] = 'Dokument endgültig gelöscht.'
  await refresh(target.kind)
}

async function download(file: { id: string; current_version_id: string | null }) {
  const ctx = context
  if (!ctx || ctx.signal.aborted || downloading.value || !file.current_version_id) return
  downloading.value = file.id
  downloadError.value = ''
  try {
    await downloadDocument({
      ...ctx,
      config,
      documentId: file.id,
      ownerId: props.person.id,
      expectedVersionId: file.current_version_id,
    })
  } catch {
    if (!ctx.signal.aborted) downloadError.value = file.id
  } finally {
    if (!ctx.signal.aborted) downloading.value = ''
  }
}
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
        <Button
          v-if="ctx.permissions.includes('contracts.manage')"
          as-child
          variant="outline"
          size="sm"
          shape="pill"
          class="ms-auto"
        >
          <NuxtLink :to="'/admin/contracts?user=' + person.id">
            <FileText aria-hidden="true" />Verträge verwalten
          </NuxtLink>
        </Button>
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
            <Alert v-if="errors[kind]" tone="destructive">{{ errors[kind] }}</Alert>
            <Alert v-if="notices[kind]" tone="success">{{ notices[kind] }}</Alert>
          </template>
          <AsyncState v-if="failed[kind]" state="unavailable" @retry="refresh(kind)" />
          <AsyncState v-else-if="!files[kind]" state="loading" />
          <p v-else-if="!files[kind]?.length" class="text-sm text-muted-foreground">
            Keine Dateien hinterlegt.
          </p>
          <ul v-else class="divide-y divide-hairline rounded-xl border border-hairline bg-elevated px-3">
            <li v-for="file in files[kind]" :key="file.id" class="grid min-w-0 gap-2 py-3">
              <div class="flex min-w-0 items-start gap-2">
                <FileText class="mt-0.5 size-4 shrink-0 text-muted-foreground" aria-hidden="true" />
                <span class="min-w-0 flex-1 wrap-anywhere font-medium">{{ file.original_name }}</span>
                <Badge v-if="file.status !== 'clean' || !file.current_version_id" variant="secondary">
                  {{ statusLabel(file.status) }}
                </Badge>
              </div>
              <div class="flex flex-wrap items-center gap-1.5">
                <Button
                  v-if="file.status === 'clean' && file.current_version_id"
                  variant="outline"
                  size="sm"
                  shape="pill"
                  :aria-label="file.original_name + ' herunterladen'"
                  :disabled="!!downloading"
                  @click="download(file)"
                >
                  <Download class="size-4" aria-hidden="true" />
                  Herunterladen
                </Button>
                <Button
                  v-if="canManageFile(file)"
                  variant="outline"
                  size="sm"
                  shape="pill"
                  :aria-label="file.original_name + ' umbenennen'"
                  :disabled="!!renaming || !!deleting || !!sending"
                  @click="openRenameDialog(file)"
                >
                  <Pencil class="size-4" aria-hidden="true" />
                  Umbenennen
                </Button>
                <Button
                  v-if="editable"
                  variant="outline"
                  size="sm"
                  shape="pill"
                  :aria-label="file.original_name + ' ersetzen oder neu hochladen'"
                  :disabled="!!sending || !!renaming || !!deleting"
                  @click="openReplaceDialog(file)"
                >
                  <Upload class="size-4" aria-hidden="true" />
                  Ersetzen / Neu hochladen
                </Button>
                <Button
                  v-if="canManageFile(file)"
                  variant="outline"
                  size="sm"
                  shape="pill"
                  :aria-label="file.original_name + ' archivieren'"
                  :disabled="!!deleting || !!renaming || !!downloading"
                  @click="openArchiveDialog(file)"
                >
                  <Archive class="size-4" aria-hidden="true" />
                  Archivieren
                </Button>
                <Button
                  v-if="canPermanentDeleteDocument"
                  variant="ghost"
                  size="sm"
                  shape="pill"
                  class="text-danger hover:bg-danger/10 hover:text-danger"
                  :aria-label="file.original_name + ' endgültig löschen'"
                  :disabled="!!deleting || !!renaming || !!downloading"
                  @click="openPermanentDelete(kind, file)"
                >
                  <Trash2 class="size-4" aria-hidden="true" />
                  Endgültig löschen
                </Button>
              </div>
              <p v-if="downloadError === file.id" class="text-sm text-danger" role="alert">
                Download fehlgeschlagen. Aktualisiere die Dateiliste und versuche es erneut.
              </p>
            </li>
          </ul>
        </section>
      </div>
      <Dialog
        v-if="renamingFile"
        :open="!!renamingFile"
        title="Dokument umbenennen"
        :description="'Dateiname für ' + renamingFile.original_name + ' ändern.'"
        class="w-[min(36rem,calc(100%-2rem))]"
        @update:open="closeRenameDialog"
      >
        <form class="grid gap-4" @submit.prevent="submitRename">
          <div class="grid gap-1.5">
            <Label for="managed-document-name">Neuer Dateiname</Label>
            <Input
              id="managed-document-name"
              v-model="renameValue"
              maxlength="200"
              required
              :disabled="!!renaming"
            />
          </div>
          <Alert v-if="renameError" tone="destructive">{{ renameError }}</Alert>
          <div class="flex flex-wrap justify-end gap-2">
            <Button
              type="button"
              variant="outline"
              shape="pill"
              :disabled="!!renaming"
              @click="closeRenameDialog(false)"
            >
              Abbrechen
            </Button>
            <Button type="submit" shape="pill" :disabled="!!renaming || !renameValue.trim()">
              {{ renaming ? 'Wird gespeichert …' : 'Speichern' }}
            </Button>
          </div>
        </form>
      </Dialog>
      <Dialog
        v-if="replacingFile"
        :open="!!replacingFile"
        title="Ersetzen / Neu hochladen"
        :description="'Neue Datei im Bereich ' + labels[replacingFile.kind] + ' hinterlegen.'"
        class="w-[min(36rem,calc(100%-2rem))]"
        @update:open="closeReplaceDialog"
      >
        <div class="grid gap-4">
          <p class="text-sm text-muted-foreground">
            Aktuelle Datei:
            <strong class="wrap-anywhere text-foreground">{{ replacingFile.original_name }}</strong>
          </p>
          <Alert tone="info">
            Die hochgeladene Datei wird als neues Dokument im Konto gespeichert. Die bisherige Datei bleibt
            erhalten, bis du sie archivierst.
          </Alert>
          <ProfileUpload
            :label="labels[replacingFile.kind]"
            :disabled="!!sending"
            :busy="sending === replacingFile.kind"
            :error="replaceError"
            notice=""
            @edit="replaceError = ''"
            @submit="(file, request) => replacingFile && upload(replacingFile.kind, file, request, true)"
          />
          <div class="flex justify-end">
            <Button
              type="button"
              variant="outline"
              shape="pill"
              :disabled="!!sending"
              @click="closeReplaceDialog(false)"
            >
              Abbrechen
            </Button>
          </div>
        </div>
      </Dialog>
      <Dialog
        v-if="archivingFile"
        :open="!!archivingFile"
        title="Dokument archivieren"
        description="Die Datei wird aus der aktiven Übersicht entfernt."
        class="w-[min(36rem,calc(100%-2rem))]"
        @update:open="closeArchiveDialog"
      >
        <div class="grid gap-4">
          <p class="text-sm text-muted-foreground">
            Möchtest du
            <strong class="wrap-anywhere text-foreground">{{ archivingFile.original_name }}</strong>
            wirklich archivieren? Die Datei ist danach nicht mehr für Lehrkraft oder Kundschaft sichtbar.
          </p>
          <Alert v-if="archiveError" tone="destructive">{{ archiveError }}</Alert>
          <div class="flex flex-wrap justify-end gap-2">
            <Button
              type="button"
              variant="outline"
              shape="pill"
              :disabled="!!deleting"
              @click="closeArchiveDialog(false)"
            >
              Abbrechen
            </Button>
            <Button
              type="button"
              variant="destructive"
              shape="pill"
              :disabled="!!deleting"
              @click="confirmArchive"
            >
              {{ deleting ? 'Wird archiviert …' : 'Archivieren bestätigen' }}
            </Button>
          </div>
        </div>
      </Dialog>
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
    <template v-else-if="details">
      <h3 v-if="!hideHeading" class="font-display font-semibold wrap-anywhere">
        {{ details.display_name || person.display_name }}
      </h3>
      <p v-if="details.bio_de || details.bio_en" class="whitespace-pre-wrap wrap-anywhere">
        {{ details.bio_de || details.bio_en }}
      </p>
      <p v-if="details.teaching_experience" class="whitespace-pre-wrap wrap-anywhere">
        {{ details.teaching_experience }}
      </p>
      <p v-if="details.teaching_minutes !== null" class="tabular-nums">
        Unterrichtszeit {{ details.teaching_minutes.toLocaleString('de') }} Min.
      </p>
      <p v-if="details.languages.length" class="wrap-anywhere">
        Sprachen · {{ details.languages.join(', ') }}
      </p>
      <div v-if="details.topics.length" class="flex flex-wrap gap-2">
        <Badge
          v-for="topic in details.topics"
          :key="topic.id"
          :variant="topic.verified ? 'success' : 'outline'"
          class="whitespace-normal wrap-anywhere"
        >
          {{ topic.label_de || topic.label_en }}{{ topic.verified ? ' · bestätigt' : '' }}
        </Badge>
      </div>
      <template v-if="!hideDocuments">
        <Button
          v-if="details.cv"
          variant="outline"
          shape="pill"
          class="justify-self-start"
          :disabled="!!downloading"
          @click="download(details.cv)"
          ><Download aria-hidden="true" />Lebenslauf herunterladen</Button
        >
        <section v-if="detailCertificates.length" class="grid min-w-0 gap-2">
          <h4 class="font-display font-semibold">Qualifikationsnachweise / Zertifikate</h4>
          <ul class="divide-y divide-hairline rounded-xl border border-hairline bg-elevated px-3">
            <li
              v-for="cert in detailCertificates"
              :key="cert.id"
              class="flex min-w-0 flex-wrap items-center justify-between gap-2 py-2"
            >
              <div class="flex min-w-0 items-center gap-2">
                <FileText class="size-4 shrink-0 text-muted-foreground" aria-hidden="true" />
                <span class="min-w-0 wrap-anywhere">{{ cert.name }}</span>
              </div>
              <Button
                variant="outline"
                size="sm"
                shape="pill"
                :aria-label="cert.name + ' herunterladen'"
                :disabled="!!downloading"
                @click="download(cert)"
              >
                <Download class="size-4" aria-hidden="true" />
                Herunterladen
              </Button>
            </li>
          </ul>
        </section>
        <Alert v-if="downloadError" tone="destructive">
          Download fehlgeschlagen. Öffne das Profil erneut.
        </Alert>
      </template>
    </template>
    <AsyncState v-else-if="!failure" state="loading" />
  </section>
</template>
