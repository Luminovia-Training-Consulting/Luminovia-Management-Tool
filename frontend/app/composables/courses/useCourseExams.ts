import { computed, ref, shallowRef, watch, type ComputedRef } from 'vue'
import {
  importExamGrades,
  isExamConflictError,
  readAcademyExamPdfOptions,
  readPublishedExamResults,
  readTimedExamState,
  removeExamPdf,
  saveExamGrades,
  saveExamSchedule,
  setExamExtraTime,
  setExamRequired,
  shareExamPdf,
  submitCourseExam,
  uploadExamPdf,
  uploadExamSubmission,
  type AcademyExamPdfOption,
  type ExamAudience,
  type ExamGradeImportRow,
  type ExamResults,
  type TimedExam,
} from '~/lib/course-exams'
import { downloadCourseDocument } from '~/lib/document-download'
import { uploadFailure } from '~/lib/document-upload'
import { invalidateDomainQueries } from '~/lib/query-client'
import type { CourseWorkspace, WorkspaceContext } from '~/lib/course-workspace'

export interface UseCourseExamsOptions {
  ctx: ComputedRef<WorkspaceContext>
  room: ComputedRef<CourseWorkspace>
  disabled: ComputedRef<boolean>
}

export function useCourseExams(options: UseCourseExamsOptions) {
  const { ctx, room, disabled } = options
  const timedExam = shallowRef<TimedExam | null>(null)
  const pdfOptions = shallowRef<AcademyExamPdfOption[]>([])
  const publishedResults = shallowRef<ExamResults | null>(null)
  const loading = ref(false)
  const pdfOptionsLoading = ref(false)
  const resultsLoading = ref(false)
  const busy = ref(false)
  const error = ref('')
  const notice = ref('')
  const conflict = ref(false)
  const reloadTick = ref(0)
  const stagedSubmissionVersion = ref<string>()
  const submittedReceipt = ref<string>()

  const canEdit = computed(() => Boolean(room.value.exams?.can_edit) && room.value.writable)
  const canPublishStudentPaper = computed(
    () => room.value.academy && canEdit.value && Boolean(room.value.exams?.required),
  )
  const hasStudentPaper = computed(
    () =>
      Boolean(timedExam.value?.title) ||
      Boolean(room.value.exams?.documents.some((doc) => (doc.audience ?? 'students') === 'students')),
  )

  function invalidateExamCaches() {
    const id = room.value.id
    invalidateDomainQueries(`course-detail:${id}`, 'course-readiness-batch:', 'course-gradebook:')
  }

  async function loadTimedExam() {
    const scope = ctx.value
    if (scope.signal.aborted) return
    loading.value = true
    error.value = ''
    try {
      const next = await readTimedExamState(scope, room.value.id)
      if (!scope.signal.aborted) {
        timedExam.value = next
        if (next?.submitted_at) submittedReceipt.value = next.submitted_at
      }
    } catch {
      if (!scope.signal.aborted) {
        error.value = 'Prüfungsdaten konnten nicht geladen werden.'
      }
    } finally {
      if (!scope.signal.aborted) loading.value = false
    }
  }

  async function loadPdfOptions() {
    const scope = ctx.value
    if (!canPublishStudentPaper.value || !hasStudentPaper.value || scope.signal.aborted) {
      pdfOptions.value = []
      return
    }
    pdfOptionsLoading.value = true
    try {
      const list = await readAcademyExamPdfOptions(scope, room.value.id)
      if (!scope.signal.aborted) pdfOptions.value = list
    } catch {
      if (!scope.signal.aborted) pdfOptions.value = []
    } finally {
      if (!scope.signal.aborted) pdfOptionsLoading.value = false
    }
  }

  async function loadResults(params: { participant?: string; organisation?: string; run?: string } = {}) {
    const scope = ctx.value
    if (scope.signal.aborted) return
    resultsLoading.value = true
    try {
      const data = await readPublishedExamResults(scope, params)
      if (!scope.signal.aborted) publishedResults.value = data
    } catch {
      if (!scope.signal.aborted) publishedResults.value = null
    } finally {
      if (!scope.signal.aborted) resultsLoading.value = false
    }
  }

  async function runAction<T>(
    operation: () => Promise<T>,
    successMessage: string,
    failureMessage = 'Vorgang konnte nicht bestätigt werden. Bitte Angaben und Berechtigung prüfen.',
    onConflict?: () => void,
  ): Promise<T | undefined> {
    if (disabled.value || busy.value || ctx.value.signal.aborted) return undefined
    busy.value = true
    error.value = ''
    notice.value = ''
    conflict.value = false
    try {
      const result = await operation()
      if (ctx.value.signal.aborted) return undefined
      notice.value = successMessage
      invalidateExamCaches()
      return result
    } catch (err) {
      if (ctx.value.signal.aborted) return undefined
      if (isExamConflictError(err)) {
        conflict.value = true
        onConflict?.()
        error.value = 'Die Prüfungsdaten wurden inzwischen geändert. Bitte lade den aktuellen Stand neu.'
      } else {
        error.value = failureMessage
      }
      return undefined
    } finally {
      if (!ctx.value.signal.aborted) busy.value = false
    }
  }

  async function updateRequired(required: boolean, onDone?: () => void) {
    const version = room.value.exams?.version
    if (!canEdit.value || version === null || version === undefined) return
    const result = await runAction(
      () => setExamRequired(ctx.value, room.value.id, required, version),
      'Prüfungseinstellung gespeichert.',
    )
    if (result) {
      await loadTimedExam()
      onDone?.()
    }
  }

  async function uploadAndSharePdf(
    file: File,
    clientId: string,
    audience: ExamAudience,
    existingVersionId?: string,
    onDone?: () => void,
  ): Promise<string | undefined> {
    if (!canEdit.value) return undefined
    if (audience === 'students' && !hasStudentPaper.value) {
      error.value = 'Speichere zuerst das Zeitfenster, um das Aufgabenblatt freizugeben.'
      return undefined
    }
    if (audience === 'exam_staff' && !room.value.access.staff) return undefined
    let scannedVersion = existingVersionId
    const shared = await runAction(
      async () => {
        if (!scannedVersion) {
          scannedVersion = await uploadExamPdf(
            ctx.value,
            room.value.id,
            file,
            clientId,
            audience,
            room.value.academy,
          )
        }
        await shareExamPdf(ctx.value, room.value.id, scannedVersion, audience)
        return scannedVersion
      },
      'Prüfungsdatei freigegeben.',
      scannedVersion
        ? 'Die Dateiprüfung ist bestätigt. Versuche die Freigabe erneut.'
        : uploadFailure(new Error('upload_failed'), 10),
    )
    if (shared) {
      await Promise.all([loadTimedExam(), loadPdfOptions()])
      onDone?.()
      return undefined
    }
    return scannedVersion
  }

  async function publishRetainedPdf(versionId: string, onDone?: () => void) {
    if (!canPublishStudentPaper.value || !pdfOptions.value.some((item) => item.id === versionId)) return
    const ok = await runAction(async () => {
      await shareExamPdf(ctx.value, room.value.id, versionId, 'students')
      return true
    }, 'Prüfungsdatei freigegeben.')
    if (ok) {
      await Promise.all([loadTimedExam(), loadPdfOptions()])
      onDone?.()
    }
  }

  async function withdrawPdf(examId: string, onDone?: () => void) {
    if (!canEdit.value) return
    const ok = await runAction(async () => {
      await removeExamPdf(ctx.value, room.value.id, examId)
      return true
    }, 'Freigabe zurückgenommen.')
    if (ok) {
      await Promise.all([loadTimedExam(), loadPdfOptions()])
      onDone?.()
    }
  }

  async function downloadExamPdf(docId: string, name: string) {
    if (busy.value || ctx.value.signal.aborted) return
    busy.value = true
    error.value = ''
    try {
      await downloadCourseDocument({ ...ctx.value, courseDocument: { kind: 'exam', id: docId }, name })
    } catch {
      if (!ctx.value.signal.aborted) error.value = 'Prüfungsdatei konnte nicht heruntergeladen werden.'
    } finally {
      if (!ctx.value.signal.aborted) busy.value = false
    }
  }

  async function downloadSubmission(versionId: string, fileName: string) {
    if (busy.value || ctx.value.signal.aborted) return
    busy.value = true
    error.value = ''
    try {
      await downloadCourseDocument({
        ...ctx.value,
        courseDocument: { kind: 'participant_submission', id: room.value.id, version_id: versionId },
        name: fileName,
      })
    } catch {
      if (!ctx.value.signal.aborted) error.value = 'Abgabe konnte nicht heruntergeladen werden.'
    } finally {
      if (!ctx.value.signal.aborted) busy.value = false
    }
  }

  async function saveSchedule(input: {
    title: string
    visible_from: string
    starts_at: string
    ends_at: string
    pass_percent: number
    version: number
  }): Promise<boolean> {
    const ok = await runAction(async () => {
      await saveExamSchedule(ctx.value, room.value.id, input)
      return true
    }, 'Klausurzeitplan gespeichert.')
    if (ok) {
      await loadTimedExam()
      return true
    }
    return false
  }

  async function updateExtraTime(
    participantId: string,
    extraMinutes: number,
    expectedRevision: number,
  ): Promise<boolean> {
    const ok = await runAction(
      () => setExamExtraTime(ctx.value, room.value.id, participantId, extraMinutes, expectedRevision),
      'Bearbeitungszeit gespeichert.',
    )
    if (ok !== undefined) {
      await loadTimedExam()
      return true
    }
    return false
  }

  async function stageSubmission(file: File, clientId: string): Promise<boolean> {
    let uploadErr = ''
    const versionId = await runAction(
      async () => {
        try {
          return await uploadExamSubmission(ctx.value, room.value.id, file, clientId)
        } catch (err) {
          uploadErr = uploadFailure(err, 10)
          throw err
        }
      },
      'Dateiformat geprüft. Bestätige jetzt die verbindliche Abgabe.',
      uploadErr || 'Upload nicht bestätigt. Bitte Datei (max. 10 MiB) und Verbindung prüfen.',
    )
    if (versionId) {
      stagedSubmissionVersion.value = versionId
      await loadTimedExam()
      return true
    }
    if (uploadErr) error.value = uploadErr
    return false
  }

  async function confirmSubmission(versionId: string): Promise<boolean> {
    const receipt = await runAction(
      () => submitCourseExam(ctx.value, room.value.id, versionId),
      'Klausur verbindlich abgegeben.',
    )
    if (receipt) {
      submittedReceipt.value = receipt
      stagedSubmissionVersion.value = undefined
      await loadTimedExam()
      return true
    }
    return false
  }

  async function saveGrades(
    scores: Record<string, number>,
    version: number,
    publish: boolean,
  ): Promise<boolean> {
    const ok = await runAction(
      async () => {
        await saveExamGrades(ctx.value, room.value.id, scores, version, publish)
        return true
      },
      publish ? 'Bewertungen veröffentlicht.' : 'Bewertungen gespeichert.',
    )
    if (ok) {
      await loadTimedExam()
      if (publish) await loadResults({ run: room.value.id })
      return true
    }
    return false
  }

  async function importGrades(
    version: number,
    rows: readonly ExamGradeImportRow[],
  ): Promise<number | undefined> {
    const count = await runAction(
      () => importExamGrades(ctx.value, room.value.id, version, rows),
      'Bewertungen importiert.',
    )
    if (count !== undefined) await loadTimedExam()
    return count
  }

  function refresh() {
    conflict.value = false
    error.value = ''
    notice.value = ''
    reloadTick.value++
  }

  watch(
    [() => room.value.id, () => ctx.value.session.user.id, reloadTick],
    () => {
      void loadTimedExam()
      void loadPdfOptions()
      void loadResults({ run: room.value.id })
    },
    { immediate: true },
  )

  return {
    timedExam,
    pdfOptions,
    publishedResults,
    loading,
    pdfOptionsLoading,
    resultsLoading,
    busy,
    error,
    notice,
    conflict,
    stagedSubmissionVersion,
    submittedReceipt,
    canEdit,
    canPublishStudentPaper,
    hasStudentPaper,
    loadTimedExam,
    loadPdfOptions,
    loadResults,
    updateRequired,
    uploadAndSharePdf,
    publishRetainedPdf,
    withdrawPdf,
    downloadExamPdf,
    downloadSubmission,
    saveSchedule,
    updateExtraTime,
    stageSubmission,
    confirmSubmission,
    saveGrades,
    importGrades,
    refresh,
  }
}
