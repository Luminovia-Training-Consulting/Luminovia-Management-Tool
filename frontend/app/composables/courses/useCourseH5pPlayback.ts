import { computed, onScopeDispose, ref, shallowRef, watch, type ComputedRef } from 'vue'
import { readCourseArchive } from '~/lib/document-download'
import { uploadDocument, uploadFailure } from '~/lib/document-upload'
import {
  courseH5pAction,
  h5pRuntimeHost,
  loadCourseH5pPackages,
  saveCourseH5pProgress,
  type CourseH5pPackage,
  type H5pCatalogue,
  type H5pProgress,
} from '~/lib/h5p-playback'
import type { H5pPlayback } from '~/lib/h5p-runtime-package'
import { abortSignalAny, abortSignalTimeout } from '~/lib/abort-signal'
import { assertCurrent } from '~/lib/portal-setup'
import { safeRandomUuid } from '~/lib/random-uuid'
import type { WorkspaceContext } from '~/lib/course-workspace'

export interface H5pLaunchState {
  id: string
  title: string
  practice: boolean
  sessionId: string
  url: string
  origin: string
  assets: H5pPlayback['assets']
}

export interface H5pReviewedUpload {
  file: File
  title: string
  sha256: string
  clientId: string
}

export interface UseCourseH5pPlaybackOptions {
  ctx: ComputedRef<WorkspaceContext | undefined>
  runId: ComputedRef<string>
  rawHost: ComputedRef<string>
  allowAssessment: ComputedRef<boolean>
  existingOnly: ComputedRef<boolean>
}

export function useCourseH5pPlayback(opts: UseCourseH5pPlaybackOptions) {
  const catalogue = shallowRef<H5pCatalogue>()
  const loading = ref(false)
  const loadError = ref(false)
  const loadWarning = ref('')
  const busy = ref(false)
  const reviewing = ref(false)
  const loadingLaunch = ref(false)
  const error = ref('')
  const notice = ref('')
  const practice = ref(false)
  const reviewed = shallowRef<H5pReviewedUpload | null>(null)
  const launch = shallowRef<H5pLaunchState | null>(null)
  const withdrawing = shallowRef<CourseH5pPackage | null>(null)
  const openedId = ref('')
  const reloadTick = ref(0)
  const online = ref(typeof navigator === 'undefined' ? true : navigator.onLine !== false)

  const onOnline = () => {
    online.value = true
  }
  const onOffline = () => {
    online.value = false
  }
  if (typeof window !== 'undefined') {
    window.addEventListener('online', onOnline)
    window.addEventListener('offline', onOffline)
  }

  let listController: AbortController | undefined
  let launchController: AbortController | undefined
  const actionController = new AbortController()
  onScopeDispose(() => {
    listController?.abort()
    launchController?.abort()
    actionController.abort()
    if (typeof window !== 'undefined') {
      window.removeEventListener('online', onOnline)
      window.removeEventListener('offline', onOffline)
    }
  })

  const host = computed(() =>
    h5pRuntimeHost(opts.rawHost.value, typeof window !== 'undefined' ? window.location.hostname : ''),
  )

  const visible = computed(() => {
    if (!opts.existingOnly.value) return true
    return online.value && Boolean(catalogue.value?.packages.length)
  })

  function resetSelection() {
    launchController?.abort()
    openedId.value = ''
    launch.value = null
    reviewed.value = null
    withdrawing.value = null
    practice.value = false
    loadWarning.value = ''
    error.value = ''
    notice.value = ''
  }

  watch(
    [() => opts.ctx.value?.session.user.id ?? '', opts.runId, online, reloadTick],
    ([actor, run, isOnline], [prevActor, prevRun], cleanup) => {
      if (actor !== prevActor || run !== prevRun) {
        catalogue.value = undefined
        resetSelection()
      }
      listController?.abort()
      if (!isOnline || !opts.ctx.value || !actor || !run) {
        loading.value = false
        return
      }
      const scope = opts.ctx.value
      const controller = new AbortController()
      listController = controller
      cleanup(() => controller.abort())
      loading.value = true
      loadError.value = false
      void loadCourseH5pPackages(scope.client, scope.session, run, controller.signal)
        .then((data) => {
          if (controller.signal.aborted) return
          if (loadWarning.value && error.value === loadWarning.value) {
            error.value = ''
          }
          loadWarning.value = ''
          catalogue.value = data
          if (openedId.value && !data.packages.some((item) => item.id === openedId.value)) {
            closeLaunch()
          }
        })
        .catch(() => {
          if (controller.signal.aborted) return
          if (!catalogue.value) {
            loadError.value = true
          } else {
            const msg =
              'Aktualisierung der H5P-Aktivitäten fehlgeschlagen. Die aktive Aktivität bleibt geöffnet.'
            loadWarning.value = msg
            if (!error.value || error.value === msg) error.value = msg
          }
        })
        .finally(() => {
          if (!controller.signal.aborted) loading.value = false
        })
    },
    { immediate: true, flush: 'sync' },
  )

  function reload() {
    reloadTick.value++
  }

  async function selectFile(file: File) {
    if (reviewing.value || busy.value || opts.existingOnly.value) return
    error.value = ''
    notice.value = ''
    reviewed.value = null
    reviewing.value = true
    try {
      const parser = await import('~/lib/h5p-runtime-package')
      const metadata = await parser.reviewH5pPackage(file)
      reviewed.value = {
        file,
        title: metadata.title,
        sha256: metadata.sha256,
        clientId: safeRandomUuid(),
      }
    } catch {
      error.value = 'Die H5P-Datei konnte nicht geprüft werden oder nutzt nicht unterstützte Bibliotheken.'
    } finally {
      reviewing.value = false
    }
  }

  async function publish() {
    const scope = opts.ctx.value
    const selected = reviewed.value
    if (!scope || !selected || !host.value || busy.value || opts.existingOnly.value) return
    busy.value = true
    error.value = ''
    notice.value = ''
    let uploading = false
    try {
      await assertCurrent(scope.client, scope.session)
      uploading = true
      const doc = await uploadDocument(
        scope.client,
        scope.session,
        scope.config,
        { scope: 'h5p-package', kind: 'h5p_package', runId: opts.runId.value },
        selected.file,
        selected.clientId,
        actionController.signal,
      )
      uploading = false
      await courseH5pAction(
        scope.client,
        scope.session,
        {
          runId: opts.runId.value,
          versionId: doc.current_version_id,
          action: 'publish',
          payload: {
            title: selected.title,
            sha256: selected.sha256,
            ...(practice.value || !opts.allowAssessment.value ? { practice: true } : {}),
          },
        },
        actionController.signal,
      )
      if (actionController.signal.aborted) return
      reviewed.value = null
      practice.value = false
      notice.value = 'H5P-Aktivität veröffentlicht.'
      reload()
    } catch (cause) {
      if (!actionController.signal.aborted) {
        error.value = uploading
          ? uploadFailure(cause, 10)
          : 'Die H5P-Aktivität konnte nicht veröffentlicht werden.'
      }
    } finally {
      if (!actionController.signal.aborted) busy.value = false
    }
  }

  async function openPackage(item: CourseH5pPackage) {
    const scope = opts.ctx.value
    const runtimeHost = host.value
    if (!scope || !runtimeHost || loadingLaunch.value) return
    launchController?.abort()
    const controller = new AbortController()
    launchController = controller
    const signal = abortSignalAny([controller.signal, abortSignalTimeout(30_000)])
    openedId.value = item.id
    launch.value = null
    error.value = ''
    loadingLaunch.value = true
    try {
      await assertCurrent(scope.client, scope.session)
      const [blob, parser] = await Promise.all([
        readCourseArchive({
          client: scope.client,
          session: scope.session,
          config: scope.config,
          signal,
          archiveFormat: 'h5p',
          runId: opts.runId.value,
          versionId: item.id,
          name: `${item.title}.h5p`,
          sha256: item.sha256,
        }),
        import('~/lib/h5p-runtime-package'),
      ])
      const prepared = await parser.readH5pPlayback(blob, signal)
      if (prepared.sha256 !== item.sha256 || prepared.title !== item.title) {
        throw new Error('h5p_version_changed')
      }
      await assertCurrent(scope.client, scope.session)
      signal.throwIfAborted()
      const sessionId = safeRandomUuid()
      const url = new URL(`https://${sessionId}.${runtimeHost}/h5p/`)
      url.searchParams.set('session', sessionId)
      launch.value = {
        id: item.id,
        title: item.title,
        practice: item.practice === true,
        sessionId,
        url: url.href,
        origin: url.origin,
        assets: prepared.assets,
      }
    } catch {
      if (!controller.signal.aborted) {
        openedId.value = ''
        error.value = 'Die H5P-Aktivität konnte nicht geladen werden.'
      }
    } finally {
      if (!controller.signal.aborted) loadingLaunch.value = false
    }
  }

  function closeLaunch() {
    launchController?.abort()
    openedId.value = ''
    launch.value = null
    loadingLaunch.value = false
  }

  async function reportProgress(data: H5pProgress) {
    const scope = opts.ctx.value
    const active = launch.value
    if (!scope || !active || !catalogue.value?.can_complete) return
    if (active.practice && !data.completed) return
    const payload: H5pProgress = active.practice ? { completed: true, score: null } : data
    try {
      await saveCourseH5pProgress(
        scope.client,
        scope.session,
        opts.runId.value,
        active.id,
        payload,
        actionController.signal,
      )
      if (!actionController.signal.aborted) reload()
    } catch {
      if (!actionController.signal.aborted) {
        error.value = 'Der H5P-Fortschritt konnte nicht gespeichert werden.'
      }
    }
  }

  async function confirmWithdraw() {
    const scope = opts.ctx.value
    const target = withdrawing.value
    if (!scope || !target || busy.value) return
    busy.value = true
    error.value = ''
    notice.value = ''
    try {
      await courseH5pAction(
        scope.client,
        scope.session,
        { runId: opts.runId.value, versionId: target.id, action: 'withdraw', payload: {} },
        actionController.signal,
      )
      if (actionController.signal.aborted) return
      if (openedId.value === target.id) closeLaunch()
      withdrawing.value = null
      notice.value = 'H5P-Aktivität zurückgezogen.'
      reload()
    } catch {
      if (!actionController.signal.aborted) {
        error.value = 'Die H5P-Aktivität konnte nicht zurückgezogen werden.'
      }
    } finally {
      if (!actionController.signal.aborted) busy.value = false
    }
  }

  return {
    catalogue,
    online,
    host,
    visible,
    loading,
    loadError,
    loadWarning,
    busy,
    reviewing,
    loadingLaunch,
    error,
    notice,
    practice,
    reviewed,
    launch,
    withdrawing,
    reload,
    selectFile,
    publish,
    openPackage,
    closeLaunch,
    reportProgress,
    confirmWithdraw,
  }
}
