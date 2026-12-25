import { computed, onScopeDispose, ref, shallowRef, watch, type ComputedRef } from 'vue'
import {
  downloadCourseSubmission,
  readCourseSubmissions,
  setCourseSubmissionsEnabled,
  uploadCourseSubmissionFile,
  withdrawCourseSubmission,
  type CourseSubmissionEntry,
  type CourseSubmissionProjection,
} from '~/lib/course-submissions'
import type { CourseWorkspace, WorkspaceContext } from '~/lib/course-workspace'
import { learningSubmissionMaxBytes, uploadFailure } from '~/lib/document-upload'
import { abortSignalAny } from '~/lib/abort-signal'
import { safeRandomUuid } from '~/lib/random-uuid'

export interface CourseSubmissionsOptions {
  ctx: ComputedRef<WorkspaceContext>
  room: ComputedRef<CourseWorkspace>
  zone: ComputedRef<string | null | undefined>
  disabled: ComputedRef<boolean>
  eager: ComputedRef<boolean>
}

/** Manages course submission pagination, enable toggle, upload, download, and withdrawal actions. */
export function useCourseSubmissions(opts: CourseSubmissionsOptions) {
  const opened = ref(opts.eager.value)
  watch(opts.eager, (next) => {
    if (next) opened.value = true
  })

  const cursors = shallowRef<string[]>([])
  const reloadTick = ref(0)
  const page = shallowRef<CourseSubmissionProjection>()
  const loading = ref(false)
  const busy = ref(false)
  const loadError = ref('')
  const actionError = ref('')
  const notice = ref('')
  const upload = shallowRef<{ file: File; key: string }>()
  const confirmWithdraw = shallowRef<CourseSubmissionEntry | null>(null)

  const currentCursor = computed(() => cursors.value.at(-1) ?? null)
  const effectiveZone = computed(() => opts.zone.value || opts.room.value.zone || 'Europe/Berlin')

  let activeLoad: AbortController | undefined
  const actionController = new AbortController()
  onScopeDispose(() => {
    activeLoad?.abort()
    actionController.abort()
  })

  function scopedContext(signal: AbortSignal): WorkspaceContext {
    return {
      ...opts.ctx.value,
      signal: abortSignalAny([opts.ctx.value.signal, signal]),
    }
  }

  watch(
    [opened, () => opts.room.value.id, () => opts.ctx.value.session.user.id, currentCursor, reloadTick],
    ([isOpen]) => {
      if (!isOpen) return
      activeLoad?.abort()
      const controller = new AbortController()
      activeLoad = controller
      loading.value = true
      loadError.value = ''
      void readCourseSubmissions(scopedContext(controller.signal), opts.room.value, currentCursor.value)
        .then((data) => {
          if (!controller.signal.aborted) page.value = data
        })
        .catch((err) => {
          if (controller.signal.aborted) return
          loadError.value =
            err instanceof Error && err.message === 'denied'
              ? 'Kein Zugriff auf die Kursabgaben.'
              : 'Kursabgaben konnten nicht geladen werden.'
        })
        .finally(() => {
          if (!controller.signal.aborted) loading.value = false
        })
    },
    { immediate: true },
  )

  function refresh() {
    actionError.value = ''
    reloadTick.value++
  }

  async function toggleEnabled() {
    const current = page.value
    if (!current || !current.can_manage || !opts.room.value.writable || busy.value || opts.disabled.value)
      return
    busy.value = true
    actionError.value = ''
    notice.value = ''
    try {
      const enabled = await setCourseSubmissionsEnabled(
        scopedContext(actionController.signal),
        opts.room.value,
        !current.enabled,
      )
      if (actionController.signal.aborted) return
      notice.value = enabled ? 'Abgaben aktiviert.' : 'Abgaben deaktiviert.'
      reloadTick.value++
    } catch {
      if (!actionController.signal.aborted)
        actionError.value = 'Die Einstellung konnte nicht gespeichert werden.'
    } finally {
      if (!actionController.signal.aborted) busy.value = false
    }
  }

  function selectFile(file: File) {
    if (busy.value || opts.disabled.value) return
    actionError.value = ''
    notice.value = ''
    upload.value = { file, key: safeRandomUuid() }
  }

  async function sendUpload() {
    const pending = upload.value
    if (!pending || !page.value?.can_upload || !opts.room.value.writable || busy.value || opts.disabled.value)
      return
    busy.value = true
    actionError.value = ''
    notice.value = ''
    try {
      await uploadCourseSubmissionFile(
        scopedContext(actionController.signal),
        opts.room.value,
        pending.file,
        pending.key,
      )
      if (actionController.signal.aborted) return
      upload.value = undefined
      notice.value = 'Abgabe hochgeladen.'
      cursors.value = []
      reloadTick.value++
    } catch (err) {
      if (!actionController.signal.aborted)
        actionError.value = uploadFailure(err, learningSubmissionMaxBytes / (1024 * 1024))
    } finally {
      if (!actionController.signal.aborted) busy.value = false
    }
  }

  async function downloadEntry(entry: CourseSubmissionEntry) {
    if (busy.value || opts.disabled.value) return
    busy.value = true
    actionError.value = ''
    try {
      await downloadCourseSubmission(scopedContext(actionController.signal), opts.room.value, entry)
    } catch {
      if (!actionController.signal.aborted)
        actionError.value = 'Die Datei konnte nicht heruntergeladen werden.'
    } finally {
      if (!actionController.signal.aborted) busy.value = false
    }
  }

  async function confirmRemove() {
    const entry = confirmWithdraw.value
    if (!entry || !opts.room.value.writable || busy.value || opts.disabled.value) return
    busy.value = true
    actionError.value = ''
    notice.value = ''
    try {
      await withdrawCourseSubmission(
        scopedContext(actionController.signal),
        opts.room.value,
        entry.version_id,
      )
      if (actionController.signal.aborted) return
      confirmWithdraw.value = null
      notice.value = 'Abgabe zurückgezogen.'
      reloadTick.value++
    } catch {
      if (!actionController.signal.aborted)
        actionError.value = 'Die Abgabe konnte nicht zurückgezogen werden.'
    } finally {
      if (!actionController.signal.aborted) busy.value = false
    }
  }

  return {
    opened,
    cursors,
    page,
    loading,
    busy,
    loadError,
    actionError,
    notice,
    upload,
    confirmWithdraw,
    effectiveZone,
    refresh,
    toggleEnabled,
    selectFile,
    sendUpload,
    downloadEntry,
    confirmRemove,
  }
}
