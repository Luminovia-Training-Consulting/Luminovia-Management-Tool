import { computed, ref, shallowRef } from 'vue'
import { useRuntimeConfig } from '#app'
import { z } from 'zod'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import type { CourseDetail } from '~/lib/course-library'
import { downloadDocument } from '~/lib/document-download'
import type { LibraryFile } from '~/lib/files'
import { fetchPortalQuery, invalidatePortalQueries } from '~/lib/query-client'
import { scopedRpc, type RequestContext } from '~/lib/scoped-rpc'
import { selectItem } from '~/lib/select-items'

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

export function useCourseWorkspaceFiles(getCourse: () => CourseDetail) {
  const config = useRuntimeConfig().public
  const portal = usePortal()
  const { permissions, session } = usePortalAuth()

  const fileJobId = ref(getCourse().jobs[0]?.id ?? '')
  const jobFiles = shallowRef<LibraryFile[]>([])
  const filesLoading = ref(false)
  const filesError = ref('')
  const filesNotice = ref('')
  const uploadOpen = ref(false)
  const fileCtx = shallowRef<RequestContext>()
  let filesController: AbortController | undefined

  const fileJobItems = computed(() => getCourse().jobs.map((job) => selectItem(job.title, job.id)))

  function resetFiles() {
    filesController?.abort()
    filesController = undefined
    fileCtx.value = undefined
    jobFiles.value = []
    filesLoading.value = false
    filesError.value = ''
    filesNotice.value = ''
    uploadOpen.value = false
    fileJobId.value = getCourse().jobs[0]?.id ?? ''
  }

  function ensureFileContext() {
    const current = session.value
    if (!portal || !current) return undefined
    if (!filesController || filesController.signal.aborted) {
      filesController = new AbortController()
      fileCtx.value = {
        client: portal,
        session: current,
        permissions: permissions.value,
        signal: filesController.signal,
      }
    }
    return fileCtx.value
  }

  async function loadJobFiles() {
    const jobId = fileJobId.value
    filesError.value = ''
    filesNotice.value = ''
    jobFiles.value = []
    if (!jobId) return
    const ctx = ensureFileContext()
    if (!ctx) return
    filesLoading.value = true
    try {
      const raw = await fetchPortalQuery(
        { userId: ctx.session.user.id, key: `course-job-files:${jobId}`, ttlMs: 25_000, signal: ctx.signal },
        (sharedSignal) =>
          scopedRpc({ ...ctx, signal: sharedSignal }, 'document_discovery', {
            p_search: '',
            p_tag: '',
            p_folder: null,
            p_owner: null,
            p_kind: '',
            p_job: jobId,
            p_before_at: null,
            p_before_id: null,
            p_limit: 40,
          }),
      )
      if (ctx.signal.aborted) return
      jobFiles.value = jobDocumentsPageSchema.parse(raw).items
    } catch {
      if (!ctx.signal.aborted) filesError.value = 'Kurs-Dokumente konnten nicht geladen werden.'
    } finally {
      if (!ctx.signal.aborted) filesLoading.value = false
    }
  }

  async function downloadJobFile(item: LibraryFile) {
    filesError.value = ''
    if (item.status !== 'clean' || !item.current_version_id) {
      filesError.value = 'Diese Datei wird noch geprüft und steht noch nicht zum Download bereit.'
      return
    }
    const ctx = ensureFileContext()
    if (!ctx) return
    try {
      await downloadDocument({
        client: ctx.client,
        session: ctx.session,
        config,
        signal: ctx.signal,
        documentId: item.id,
        expectedVersionId: item.current_version_id,
      })
    } catch {
      if (!ctx.signal.aborted) filesError.value = 'Datei konnte nicht heruntergeladen werden.'
    }
  }

  function onMaterialSaved() {
    uploadOpen.value = false
    filesNotice.value = 'Datei hochgeladen.'
    invalidatePortalQueries('course-job-files:')
    void loadJobFiles()
  }

  return {
    fileJobId,
    fileJobItems,
    jobFiles,
    filesLoading,
    filesError,
    filesNotice,
    uploadOpen,
    fileCtx,
    ensureFileContext,
    loadJobFiles,
    downloadJobFile,
    onMaterialSaved,
    resetFiles,
  }
}
