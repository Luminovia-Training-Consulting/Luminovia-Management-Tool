import { computed, onScopeDispose, ref, shallowRef, watch, type ComputedRef } from 'vue'
import { readCourseArchive } from '~/lib/document-download'
import { uploadDocument, uploadFailure } from '~/lib/document-upload'
import {
  changeCourseScormPackage,
  loadCourseScormPackages,
  readCourseScormRuntime,
  saveCourseScormRuntime,
  scorm2004ToCommitPayload,
  scormErrorMessages,
  type CourseScormPackage,
  type ScormCommitPayload,
  type ScormPackageList,
  type ScormRuntimeState,
} from '~/lib/scorm-course'
import type { Scorm2004Cmi } from '~/lib/lms-advanced'
import type { ScormLaunch, ScormPackageReview } from '~/lib/scorm-package'
import { scormRuntimeAddress, type ScormRuntimeConfig } from '~/lib/scorm-runtime-address'
import { assertCurrent } from '~/lib/portal-setup'
import { safeRandomUuid } from '~/lib/random-uuid'
import type { WorkspaceContext } from '~/lib/course-workspace'

export interface UseCourseScormMaterialsOptions {
  ctx: ComputedRef<WorkspaceContext | undefined>
  runId: ComputedRef<string>
  runtimeConfig: ComputedRef<ScormRuntimeConfig>
  editable: ComputedRef<boolean>
  allowRuntime: ComputedRef<boolean>
  existingOnly: ComputedRef<boolean>
}

export interface StaticScormArchive {
  pages: Map<string, string>
  launches: ScormLaunch[]
}

export interface RuntimeScormArchive {
  files: Map<string, Blob>
  launches: ScormLaunch[]
}

export function useCourseScormMaterials(opts: UseCourseScormMaterialsOptions) {
  const catalogue = shallowRef<ScormPackageList>()
  const loading = ref(false)
  const loadError = ref(false)
  const loadWarning = ref('')
  const online = ref(typeof navigator === 'undefined' ? true : navigator.onLine !== false)
  const reloadTick = ref(0)

  const selectedId = ref('')
  const openedId = ref('')
  const withdrawing = shallowRef<CourseScormPackage | null>(null)
  const withdrawBusy = ref(false)
  const withdrawError = ref('')

  // Review & publish state
  const chosen = shallowRef<{ file: File; clientId: string } | null>(null)
  const reviewBusy = ref(false)
  const reviewReport = shallowRef<ScormPackageReview | null>(null)
  const reviewError = ref('')
  const useRuntime = ref(false)
  const publishBusy = ref(false)
  const publishError = ref('')
  const publishNotice = ref('')

  // Active / Static playback state
  const staticArchive = shallowRef<StaticScormArchive | null>(null)
  const staticLoading = ref(false)
  const staticError = ref(false)
  const staticLessonId = ref('')
  const staticCompleteBusy = ref(false)
  const staticCompleteError = ref('')

  const runtimeArchive = shallowRef<RuntimeScormArchive | null>(null)
  const runtimeArchiveError = ref(false)
  const runtimeLessonId = ref('')
  const runtimeLaunchId = ref('')
  const runtimeUrl = shallowRef<URL | null>(null)
  const runtimeState = shallowRef<ScormRuntimeState | null>(null)
  const runtimeError = ref(false)
  const runtimeSaveError = ref(false)
  const runtimeSaving = ref(false)
  const runtimeSaved = ref(false)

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
  let reviewController: AbortController | undefined
  let staticController: AbortController | undefined
  let runtimeArchiveController: AbortController | undefined
  let runtimeLessonController: AbortController | undefined
  let pollTimer: ReturnType<typeof setInterval> | undefined
  const actionController = new AbortController()
  let pendingCommit: ScormCommitPayload | null = null
  let lastFailedCommit: ScormCommitPayload | null = null
  let commitLoopActive = false
  let currentRevision = 0

  onScopeDispose(() => {
    listController?.abort()
    reviewController?.abort()
    staticController?.abort()
    runtimeArchiveController?.abort()
    runtimeLessonController?.abort()
    actionController.abort()
    if (pollTimer) clearInterval(pollTimer)
    if (typeof window !== 'undefined') {
      window.removeEventListener('online', onOnline)
      window.removeEventListener('offline', onOffline)
    }
  })

  const runtimeAvailable = computed(() => {
    if (!opts.allowRuntime.value || typeof window === 'undefined') return false
    return scormRuntimeAddress('', new URL(window.location.href), opts.runtimeConfig.value) !== null
  })

  const chosenPackage = computed(() => catalogue.value?.packages.find((pkg) => pkg.id === selectedId.value))
  const activePackage = computed(() => catalogue.value?.packages.find((pkg) => pkg.id === openedId.value))
  const visible = computed(() => {
    if (!opts.existingOnly.value) return true
    return online.value && Boolean(catalogue.value?.packages.length)
  })

  function clearPlayback() {
    staticController?.abort()
    runtimeArchiveController?.abort()
    runtimeLessonController?.abort()
    staticArchive.value = null
    staticLoading.value = false
    staticError.value = false
    staticLessonId.value = ''
    staticCompleteError.value = ''
    runtimeArchive.value = null
    runtimeArchiveError.value = false
    runtimeLessonId.value = ''
    runtimeLaunchId.value = ''
    runtimeUrl.value = null
    runtimeState.value = null
    runtimeError.value = false
    runtimeSaveError.value = false
    runtimeSaving.value = false
    runtimeSaved.value = false
    pendingCommit = null
    lastFailedCommit = null
    currentRevision = 0
  }

  function resetAll() {
    clearPlayback()
    reviewController?.abort()
    chosen.value = null
    reviewReport.value = null
    reviewError.value = ''
    reviewBusy.value = false
    useRuntime.value = false
    publishError.value = ''
    publishNotice.value = ''
    loadWarning.value = ''
    selectedId.value = ''
    openedId.value = ''
    withdrawing.value = null
    withdrawError.value = ''
  }

  watch(
    [() => opts.ctx.value?.session.user.id ?? '', opts.runId, online, reloadTick],
    ([actor, run, isOnline], [prevActor, prevRun], cleanup) => {
      if (actor !== prevActor || run !== prevRun) {
        catalogue.value = undefined
        resetAll()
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
      void loadCourseScormPackages(scope.client, scope.session, run, controller.signal)
        .then((data) => {
          if (controller.signal.aborted) return
          loadWarning.value = ''
          catalogue.value = data
          if (selectedId.value && !data.packages.some((pkg) => pkg.id === selectedId.value)) {
            selectedId.value = ''
          }
          if (openedId.value && !data.packages.some((pkg) => pkg.id === openedId.value)) {
            openedId.value = ''
            clearPlayback()
          }
        })
        .catch(() => {
          if (controller.signal.aborted) return
          if (!catalogue.value) {
            loadError.value = true
          } else {
            loadWarning.value =
              'Aktualisierung der SCORM-Pakete fehlgeschlagen. Das aktive Paket bleibt geöffnet.'
          }
        })
        .finally(() => {
          if (!controller.signal.aborted) loading.value = false
        })
    },
    { immediate: true, flush: 'sync' },
  )

  watch(openedId, (next) => {
    if (pollTimer) {
      clearInterval(pollTimer)
      pollTimer = undefined
    }
    if (next && typeof window !== 'undefined') {
      pollTimer = setInterval(() => {
        if (online.value && !runtimeSaving.value) reloadTick.value++
      }, 15_000)
    }
  })

  function reload() {
    reloadTick.value++
  }

  function handleFileChange(file: File | null) {
    reviewController?.abort()
    chosen.value = file ? { file, clientId: safeRandomUuid() } : null
    reviewReport.value = null
    reviewError.value = ''
    reviewBusy.value = false
    useRuntime.value = false
    publishError.value = ''
    publishNotice.value = ''
  }

  function cancelReview() {
    reviewController?.abort()
    reviewBusy.value = false
  }

  async function inspectPackage() {
    const file = chosen.value?.file
    if (!file || reviewBusy.value) return
    reviewController?.abort()
    const controller = new AbortController()
    reviewController = controller
    reviewBusy.value = true
    reviewError.value = ''
    reviewReport.value = null
    try {
      const validator = await import('~/lib/scorm-package')
      controller.signal.throwIfAborted()
      if (!/\.zip$/i.test(file.name)) throw new validator.ScormReviewError('invalid_archive')
      if (file.size < 4 || file.size > validator.scormPackageMaxBytes) {
        throw new validator.ScormReviewError('file_size')
      }
      const review = await validator.reviewScormPackage(await file.arrayBuffer(), controller.signal)
      if (!controller.signal.aborted) reviewReport.value = review
    } catch (cause) {
      if (!controller.signal.aborted) {
        const code = cause instanceof Error ? cause.message : ''
        reviewError.value = code in scormErrorMessages ? code : 'invalid_archive'
      }
    } finally {
      if (!controller.signal.aborted) reviewBusy.value = false
    }
  }

  async function publishPackage() {
    const scope = opts.ctx.value
    const fileEntry = chosen.value
    const report = reviewReport.value
    if (!scope || !fileEntry || !report || publishBusy.value || !online.value) return
    publishBusy.value = true
    publishError.value = ''
    publishNotice.value = ''
    let uploading = false
    try {
      const bytes = await fileEntry.file.arrayBuffer()
      const useInteractive = useRuntime.value && runtimeAvailable.value
      const actual = useInteractive
        ? await (await import('~/lib/scorm-package')).reviewScormPackage(bytes, actionController.signal)
        : (
            await (
              await import('~/lib/scorm-static-package')
            ).loadScormStaticPackage(bytes, actionController.signal)
          ).report
      if (actual.sha256 !== report.sha256) throw new Error('scorm_publication_changed')
      await assertCurrent(scope.client, scope.session)
      uploading = true
      const doc = await uploadDocument(
        scope.client,
        scope.session,
        scope.config,
        { scope: 'scorm-package', kind: 'scorm_package', runId: opts.runId.value },
        fileEntry.file,
        fileEntry.clientId,
        actionController.signal,
      )
      uploading = false
      await assertCurrent(scope.client, scope.session)
      await changeCourseScormPackage(
        scope.client,
        scope.session,
        opts.runId.value,
        doc.current_version_id,
        'publish',
        {
          title: report.organisation,
          sha256: report.sha256,
          lessons: report.launches.map(({ id, title }) => ({ id, title })),
          ...(useInteractive ? { playback: 'runtime' } : {}),
        },
        actionController.signal,
      )
      if (actionController.signal.aborted) return
      publishNotice.value = 'SCORM-Paket veröffentlicht.'
      reload()
    } catch (cause) {
      if (!actionController.signal.aborted) {
        if (uploading) {
          publishError.value = uploadFailure(cause, 10)
        } else if (cause instanceof Error && cause.message === 'unsupported_playback') {
          publishError.value = scormErrorMessages.unsupported_playback ?? 'Veröffentlichung fehlgeschlagen.'
        } else {
          publishError.value = 'Das SCORM-Paket konnte nicht veröffentlicht werden.'
        }
      }
    } finally {
      if (!actionController.signal.aborted) publishBusy.value = false
    }
  }

  function selectPackage(id: string) {
    if (runtimeSaving.value) return
    selectedId.value = id
    if (openedId.value !== id) {
      openedId.value = ''
      clearPlayback()
    }
  }

  async function openSelectedPackage() {
    const pkg = chosenPackage.value
    const scope = opts.ctx.value
    if (!pkg || !scope) return
    clearPlayback()
    openedId.value = pkg.id
    if (pkg.playback === 'runtime') {
      const initialLesson = pkg.lessons.find((item) => !pkg.completed.includes(item.id)) ?? pkg.lessons[0]
      if (!initialLesson) return
      void loadRuntimeArchive(pkg, initialLesson.id)
    } else {
      const initialLesson = pkg.lessons[0]
      if (!initialLesson) return
      staticLessonId.value = initialLesson.id
      void loadStaticArchive(pkg)
    }
  }

  async function loadStaticArchive(pkg: CourseScormPackage) {
    const scope = opts.ctx.value
    if (!scope) return
    staticController?.abort()
    const controller = new AbortController()
    staticController = controller
    staticLoading.value = true
    staticError.value = false
    try {
      const [blob, parser] = await Promise.all([
        readCourseArchive({
          client: scope.client,
          session: scope.session,
          config: scope.config,
          signal: controller.signal,
          archiveFormat: 'scorm',
          runId: opts.runId.value,
          versionId: pkg.id,
          name: `${pkg.title}.zip`,
          sha256: pkg.sha256,
        }),
        import('~/lib/scorm-static-package'),
      ])
      const loaded = await parser.loadScormStaticPackage(await blob.arrayBuffer(), controller.signal)
      if (
        loaded.report.sha256 !== pkg.sha256 ||
        loaded.report.organisation !== pkg.title ||
        loaded.report.launches.length !== pkg.lessons.length ||
        loaded.report.launches.some(
          (page, idx) => page.id !== pkg.lessons[idx]?.id || page.title !== pkg.lessons[idx]?.title,
        )
      ) {
        throw new Error('scorm_publication_changed')
      }
      if (!controller.signal.aborted) {
        staticArchive.value = { pages: loaded.pages, launches: loaded.report.launches }
      }
    } catch {
      if (!controller.signal.aborted) staticError.value = true
    } finally {
      if (!controller.signal.aborted) staticLoading.value = false
    }
  }

  async function completeStaticLesson(itemId: string) {
    const scope = opts.ctx.value
    const pkg = activePackage.value
    if (!scope || !pkg || staticCompleteBusy.value) return
    staticCompleteBusy.value = true
    staticCompleteError.value = ''
    try {
      await changeCourseScormPackage(
        scope.client,
        scope.session,
        opts.runId.value,
        pkg.id,
        'complete',
        { item_id: itemId },
        actionController.signal,
      )
      if (!actionController.signal.aborted) reload()
    } catch {
      if (!actionController.signal.aborted) {
        staticCompleteError.value = 'Lektionsabschluss konnte nicht gespeichert werden.'
      }
    } finally {
      if (!actionController.signal.aborted) staticCompleteBusy.value = false
    }
  }

  async function fetchRuntimeArchive(pkg: CourseScormPackage) {
    const scope = opts.ctx.value
    if (!scope || typeof window === 'undefined' || !runtimeUrl.value) return
    runtimeArchiveController?.abort()
    const controller = new AbortController()
    runtimeArchiveController = controller
    runtimeArchiveError.value = false
    try {
      const [blob, parser] = await Promise.all([
        readCourseArchive({
          client: scope.client,
          session: scope.session,
          config: scope.config,
          signal: controller.signal,
          archiveFormat: 'scorm',
          runId: opts.runId.value,
          versionId: pkg.id,
          name: `${pkg.title}.zip`,
          sha256: pkg.sha256,
        }),
        import('~/lib/scorm-package'),
      ])
      const files = new Map<string, Blob>()
      const report = await parser.reviewScormPackage(
        await blob.arrayBuffer(),
        controller.signal,
        undefined,
        (path, bytes) => files.set(path, new Blob([bytes])),
      )
      if (
        report.sha256 !== pkg.sha256 ||
        report.organisation !== pkg.title ||
        report.launches.length !== pkg.lessons.length ||
        report.launches.some(
          (page, idx) => page.id !== pkg.lessons[idx]?.id || page.title !== pkg.lessons[idx]?.title,
        )
      ) {
        throw new Error('scorm_publication_changed')
      }
      if (!controller.signal.aborted) {
        runtimeArchive.value = { files, launches: report.launches }
      }
    } catch {
      if (!controller.signal.aborted) runtimeArchiveError.value = true
    }
  }

  async function loadRuntimeArchive(pkg: CourseScormPackage, lessonId: string) {
    const scope = opts.ctx.value
    if (!scope || typeof window === 'undefined') return
    runtimeArchiveError.value = false
    selectRuntimeLesson(pkg, lessonId)
    if (!runtimeUrl.value) return
    await fetchRuntimeArchive(pkg)
  }

  function retryRuntimeArchive() {
    const pkg = activePackage.value
    if (!pkg || pkg.playback !== 'runtime' || runtimeSaving.value) return
    runtimeArchiveError.value = false
    if (!runtimeUrl.value || !runtimeLessonId.value) {
      const initialLesson = pkg.lessons.find((item) => !pkg.completed.includes(item.id)) ?? pkg.lessons[0]
      if (initialLesson) void loadRuntimeArchive(pkg, initialLesson.id)
      return
    }
    if (!runtimeArchive.value) {
      void fetchRuntimeArchive(pkg)
    }
    if (runtimeState.value === null && runtimeError.value) {
      selectRuntimeLesson(pkg, runtimeLessonId.value)
    }
  }

  function selectRuntimeLesson(pkg: CourseScormPackage, lessonId: string) {
    if (runtimeSaving.value || typeof window === 'undefined') return
    const scope = opts.ctx.value
    if (!scope) return
    runtimeLessonController?.abort()
    const controller = new AbortController()
    runtimeLessonController = controller
    const launchId = safeRandomUuid()
    runtimeLessonId.value = lessonId
    runtimeLaunchId.value = launchId
    runtimeUrl.value = scormRuntimeAddress(launchId, new URL(window.location.href), opts.runtimeConfig.value)
    runtimeState.value = null
    runtimeError.value = false
    runtimeSaveError.value = false
    runtimeSaved.value = false
    pendingCommit = null
    lastFailedCommit = null
    currentRevision = 0
    if (!runtimeUrl.value) return
    if (!runtimeArchive.value && runtimeArchiveError.value) {
      void fetchRuntimeArchive(pkg)
    }
    void readCourseScormRuntime(
      scope.client,
      scope.session,
      { runId: opts.runId.value, versionId: pkg.id, itemId: lessonId },
      controller.signal,
    )
      .then((state) => {
        if (controller.signal.aborted) return
        runtimeState.value = state
        currentRevision = state.revision
      })
      .catch(() => {
        if (!controller.signal.aborted) runtimeError.value = true
      })
  }

  async function commitRuntime(cmi: ScormCommitPayload) {
    const scope = opts.ctx.value
    const pkg = activePackage.value
    const state = runtimeState.value
    if (!scope || !pkg || !state?.can_write) return
    const targetLaunchId = runtimeLaunchId.value
    const targetLessonId = runtimeLessonId.value
    const targetRunId = opts.runId.value
    pendingCommit = cmi
    lastFailedCommit = null
    if (commitLoopActive) return
    commitLoopActive = true
    runtimeSaving.value = true
    runtimeSaved.value = false
    runtimeSaveError.value = false
    let currentPayload: ScormCommitPayload | null = null
    try {
      while (pendingCommit && !actionController.signal.aborted) {
        if (runtimeLaunchId.value !== targetLaunchId) {
          pendingCommit = null
          return
        }
        const nextPayload = pendingCommit
        currentPayload = nextPayload
        pendingCommit = null
        await assertCurrent(scope.client, scope.session)
        const nextRevision = await saveCourseScormRuntime(
          scope.client,
          scope.session,
          {
            runId: targetRunId,
            versionId: pkg.id,
            itemId: targetLessonId,
            sessionId: targetLaunchId,
            expectedRevision: currentRevision,
            cmi: nextPayload,
          },
          actionController.signal,
        )
        if (runtimeLaunchId.value !== targetLaunchId) return
        currentRevision = nextRevision
        currentPayload = null
      }
      if (!actionController.signal.aborted && runtimeLaunchId.value === targetLaunchId) {
        runtimeSaved.value = true
        lastFailedCommit = null
      }
    } catch {
      if (!actionController.signal.aborted && runtimeLaunchId.value === targetLaunchId) {
        lastFailedCommit = pendingCommit ?? currentPayload
        pendingCommit = null
        runtimeSaveError.value = true
      }
    } finally {
      commitLoopActive = false
      if (!actionController.signal.aborted && runtimeLaunchId.value === targetLaunchId) {
        runtimeSaving.value = false
      }
    }
  }

  async function commitRuntime2004(cmi: Scorm2004Cmi) {
    await commitRuntime(scorm2004ToCommitPayload(cmi))
  }

  function retryRuntimeCommit() {
    if (runtimeSaving.value || !lastFailedCommit) return
    const payload = lastFailedCommit
    lastFailedCommit = null
    void commitRuntime(payload)
  }

  async function confirmWithdraw() {
    const scope = opts.ctx.value
    const target = withdrawing.value
    if (!scope || !target || withdrawBusy.value) return
    withdrawBusy.value = true
    withdrawError.value = ''
    try {
      await changeCourseScormPackage(
        scope.client,
        scope.session,
        opts.runId.value,
        target.id,
        'withdraw',
        {},
        actionController.signal,
      )
      if (actionController.signal.aborted) return
      if (openedId.value === target.id) {
        openedId.value = ''
        clearPlayback()
      }
      if (selectedId.value === target.id) selectedId.value = ''
      withdrawing.value = null
      reload()
    } catch {
      if (!actionController.signal.aborted) {
        withdrawError.value = 'Das SCORM-Paket konnte nicht zurückgezogen werden.'
      }
    } finally {
      if (!actionController.signal.aborted) withdrawBusy.value = false
    }
  }

  return {
    catalogue,
    online,
    visible,
    loading,
    loadError,
    loadWarning,
    runtimeAvailable,
    selectedId,
    chosenPackage,
    activePackage,
    openedId,
    withdrawing,
    withdrawBusy,
    withdrawError,
    chosen,
    reviewBusy,
    reviewReport,
    reviewError,
    useRuntime,
    publishBusy,
    publishError,
    publishNotice,
    staticArchive,
    staticLoading,
    staticError,
    staticLessonId,
    staticCompleteBusy,
    staticCompleteError,
    runtimeArchive,
    runtimeArchiveError,
    runtimeLessonId,
    runtimeLaunchId,
    runtimeUrl,
    runtimeState,
    runtimeError,
    runtimeSaveError,
    runtimeSaving,
    runtimeSaved,
    reload,
    handleFileChange,
    cancelReview,
    inspectPackage,
    publishPackage,
    selectPackage,
    openSelectedPackage,
    completeStaticLesson,
    retryRuntimeArchive,
    retryRuntimeCommit,
    selectRuntimeLesson,
    commitRuntime,
    commitRuntime2004,
    confirmWithdraw,
  }
}
