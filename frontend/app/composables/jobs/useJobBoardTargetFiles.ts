import type { Session, SupabaseClient } from '@supabase/supabase-js'
import { ref, shallowRef } from 'vue'
import { z } from 'zod'
import { downloadDocument } from '~/lib/document-download'
import { uploadDocument, uploadFailure } from '~/lib/document-upload'
import { scopes, type LibraryFile } from '~/lib/files'
import { safeRandomUuid } from '~/lib/random-uuid'
import { scopedRpc } from '~/lib/scoped-rpc'
import { selectItem, type PortalSelectItem } from '~/lib/select-items'

const jobDocumentSchema = z.object({
  id: z.uuid(),
  owner_id: z.uuid(),
  uploaded_by: z.uuid(),
  scope: z.enum(['personal', 'room', 'job_before', 'job_after']),
  kind: z.string(),
  room_id: z.uuid().nullable(),
  job_id: z.uuid().nullable(),
  original_name: z.string(),
  mime_type: z.string(),
  size_bytes: z.int().nonnegative(),
  status: z.string(),
  current_version_id: z.uuid().nullable(),
  created_at: z.iso.datetime({ offset: true }),
  deleted_at: z.null(),
  personal_tags: z.array(z.string()),
  personal_folder: z.string(),
  personal_version: z.int().nonnegative(),
})
const jobDocumentsPageSchema = z.object({ items: z.array(jobDocumentSchema).max(40) })

export const jobBoardUploadScopeItems: PortalSelectItem[] = [
  selectItem(scopes.job_before, 'job_before'),
  selectItem(scopes.job_after, 'job_after'),
]

type UseJobBoardTargetFilesOptions = {
  getPortal: () => SupabaseClient | null
  getSession: () => Session | null | undefined
  getPermissions: () => readonly string[]
  getConfig: () => { supabaseUrl: string; supabasePublishableKey: string }
  getJobId: () => string | undefined
}

export function useJobBoardTargetFiles(options: UseJobBoardTargetFilesOptions) {
  const emptySelection: ReadonlySet<string> = new Set()
  const filesOpen = ref(false)
  const jobFiles = shallowRef<LibraryFile[]>([])
  const filesLoading = ref(false)
  const filesError = ref('')
  const filesNotice = ref('')
  const uploadScope = ref<'job_before' | 'job_after'>('job_before')
  const uploadFile = shallowRef<File>()
  const uploadBusy = ref(false)
  let uploadKey = ''
  let filesAbort: AbortController | undefined
  let uploadAbort: AbortController | undefined
  let downloadAbort: AbortController | undefined

  function resetFiles() {
    filesAbort?.abort()
    uploadAbort?.abort()
    downloadAbort?.abort()
    filesAbort = undefined
    uploadAbort = undefined
    downloadAbort = undefined
    filesOpen.value = false
    jobFiles.value = []
    filesLoading.value = false
    filesError.value = ''
    filesNotice.value = ''
    uploadFile.value = undefined
    uploadBusy.value = false
    uploadKey = ''
  }

  function onUploadScopeChange(value: unknown) {
    if (value === 'job_before' || value === 'job_after') uploadScope.value = value
  }

  async function loadJobFiles(jobKey: string) {
    const portal = options.getPortal()
    const authSession = options.getSession()
    if (!portal || !authSession) return
    filesAbort?.abort()
    const controller = new AbortController()
    filesAbort = controller
    filesLoading.value = true
    filesError.value = ''
    try {
      const raw = await scopedRpc(
        {
          client: portal,
          session: authSession,
          permissions: options.getPermissions(),
          signal: controller.signal,
        },
        'document_discovery',
        {
          p_search: '',
          p_tag: '',
          p_folder: null,
          p_owner: null,
          p_kind: '',
          p_job: jobKey,
          p_before_at: null,
          p_before_id: null,
          p_limit: 40,
        },
      )
      if (controller.signal.aborted) return
      jobFiles.value = jobDocumentsPageSchema.parse(raw).items
    } catch {
      if (!controller.signal.aborted) filesError.value = 'Auftragsdateien konnten nicht geladen werden.'
    } finally {
      if (filesAbort === controller) {
        filesAbort = undefined
        filesLoading.value = false
      }
    }
  }

  function toggleJobFiles(isOpen: boolean) {
    filesOpen.value = isOpen
    const jobKey = options.getJobId()
    if (isOpen && jobKey) void loadJobFiles(jobKey)
  }

  async function downloadJobFile(item: LibraryFile) {
    const portal = options.getPortal()
    const authSession = options.getSession()
    if (!portal || !authSession) return
    filesError.value = ''
    if (item.status !== 'clean' || !item.current_version_id) {
      filesError.value = 'Diese Datei wird noch geprüft und steht noch nicht zum Download bereit.'
      return
    }
    downloadAbort?.abort()
    const controller = new AbortController()
    downloadAbort = controller
    try {
      await downloadDocument({
        client: portal,
        session: authSession,
        config: options.getConfig(),
        signal: controller.signal,
        documentId: item.id,
        expectedVersionId: item.current_version_id,
      })
    } catch {
      if (!controller.signal.aborted) filesError.value = 'Datei konnte nicht heruntergeladen werden.'
    }
  }

  function selectUploadFile(file: File) {
    uploadKey = safeRandomUuid()
    uploadFile.value = file
    filesError.value = ''
    filesNotice.value = ''
  }

  async function submitJobFile(jobKey: string) {
    const portal = options.getPortal()
    const authSession = options.getSession()
    const file = uploadFile.value
    if (!portal || !authSession || !file || uploadBusy.value) return
    uploadAbort?.abort()
    const controller = new AbortController()
    uploadAbort = controller
    uploadBusy.value = true
    filesError.value = ''
    filesNotice.value = ''
    try {
      await uploadDocument(
        portal,
        authSession,
        options.getConfig(),
        { scope: uploadScope.value, kind: 'material', jobId: jobKey },
        file,
        uploadKey || safeRandomUuid(),
        controller.signal,
      )
      if (controller.signal.aborted) return
      uploadFile.value = undefined
      uploadKey = ''
      filesNotice.value = 'Datei hochgeladen.'
      void loadJobFiles(jobKey)
    } catch (cause) {
      if (!controller.signal.aborted) filesError.value = uploadFailure(cause)
    } finally {
      if (uploadAbort === controller) {
        uploadAbort = undefined
        uploadBusy.value = false
      }
    }
  }

  return {
    emptySelection,
    filesOpen,
    jobFiles,
    filesLoading,
    filesError,
    filesNotice,
    uploadScope,
    uploadFile,
    uploadBusy,
    resetFiles,
    onUploadScopeChange,
    toggleJobFiles,
    downloadJobFile,
    selectUploadFile,
    submitJobFile,
  }
}
