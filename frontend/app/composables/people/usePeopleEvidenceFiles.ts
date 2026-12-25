import { ref, shallowRef } from 'vue'
import { downloadDocument } from '~/lib/document-download'
import { uploadFailure } from '~/lib/document-upload'
import { canManageLecturerFile, renameManagedProfileFile, validateDocumentName } from '~/lib/files'
import type { Person } from '~/lib/people-directory'
import { certificateAllowed, delegatedUpload, type PeopleContext } from '~/lib/people-details'
import type { ProfileFile } from '~/lib/profile'

export type EvidenceFileKind = ProfileFile['kind']

type UsePeopleEvidenceFilesOptions = {
  getContext: () => PeopleContext | undefined
  getPerson: () => Person
  getConfig: () => { supabaseUrl: string; supabasePublishableKey: string }
  getEditable: () => boolean
  getCanPermanentDelete: () => boolean
  refresh: (kind: EvidenceFileKind) => Promise<void>
}

export function usePeopleEvidenceFiles(options: UsePeopleEvidenceFilesOptions) {
  const removingFile = shallowRef<{ file: ProfileFile; kind: EvidenceFileKind }>()
  const renamingFile = shallowRef<ProfileFile>()
  const renameValue = ref('')
  const renameError = ref('')
  const renaming = ref('')
  const archivingFile = shallowRef<ProfileFile>()
  const archiveError = ref('')
  const replacingFile = shallowRef<ProfileFile>()
  const replaceError = ref('')
  const sending = ref('')
  const deleting = ref('')
  const downloading = ref('')
  const downloadError = ref('')
  const errors = ref({ cv: '', certificate: '' })
  const notices = ref({ cv: '', certificate: '' })

  function canManageFile(file: ProfileFile) {
    const ctx = options.getContext()
    if (!ctx || !options.getEditable()) return false
    return certificateAllowed(ctx, options.getPerson()) && canManageLecturerFile(ctx, file)
  }

  function resetFileActions() {
    removingFile.value = undefined
    renamingFile.value = undefined
    renameValue.value = ''
    renameError.value = ''
    renaming.value = ''
    archivingFile.value = undefined
    archiveError.value = ''
    replacingFile.value = undefined
    replaceError.value = ''
    sending.value = deleting.value = downloading.value = downloadError.value = ''
    errors.value = { cv: '', certificate: '' }
    notices.value = { cv: '', certificate: '' }
  }

  function edit(kind: EvidenceFileKind) {
    errors.value[kind] = ''
    notices.value[kind] = ''
  }

  async function upload(kind: EvidenceFileKind, file: File, request: string, fromReplaceDialog = false) {
    const ctx = options.getContext()
    if (!ctx || ctx.signal.aborted || !options.getEditable() || sending.value) return
    sending.value = kind
    if (fromReplaceDialog) replaceError.value = ''
    else edit(kind)
    try {
      await delegatedUpload(ctx, options.getPerson(), kind, file, request, options.getConfig())
      if (ctx.signal.aborted) return
      notices.value[kind] = fromReplaceDialog
        ? file.name + ' wurde neu hochgeladen. Die bisherige Datei kann bei Bedarf archiviert werden.'
        : file.name + ' wurde dem Konto zugeordnet.'
      if (fromReplaceDialog) replacingFile.value = undefined
      await options.refresh(kind)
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
    const ctx = options.getContext()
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
      await options.refresh(target.kind)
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
    if (!options.getEditable() || sending.value) return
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
    const ctx = options.getContext()
    const target = archivingFile.value
    if (!ctx || ctx.signal.aborted || !target || deleting.value || !canManageFile(target)) return
    archiveError.value = ''
    deleting.value = target.id
    try {
      await renameManagedProfileFile(ctx, target, target.original_name, true)
      if (ctx.signal.aborted) return
      archivingFile.value = undefined
      notices.value[target.kind] = target.original_name + ' wurde archiviert.'
      await options.refresh(target.kind)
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

  function openPermanentDelete(kind: EvidenceFileKind, file: ProfileFile) {
    if (!options.getCanPermanentDelete() || deleting.value) return
    edit(kind)
    removingFile.value = { file, kind }
  }

  async function onDocumentDeleted() {
    const target = removingFile.value
    removingFile.value = undefined
    if (!target) return
    notices.value[target.kind] = 'Dokument endgültig gelöscht.'
    await options.refresh(target.kind)
  }

  async function download(file: { id: string; current_version_id: string | null }) {
    const ctx = options.getContext()
    if (!ctx || ctx.signal.aborted || downloading.value || !file.current_version_id) return
    downloading.value = file.id
    downloadError.value = ''
    try {
      await downloadDocument({
        ...ctx,
        config: options.getConfig(),
        documentId: file.id,
        ownerId: options.getPerson().id,
        expectedVersionId: file.current_version_id,
      })
    } catch {
      if (!ctx.signal.aborted) downloadError.value = file.id
    } finally {
      if (!ctx.signal.aborted) downloading.value = ''
    }
  }

  return {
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
  }
}
