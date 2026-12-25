import { computed, ref, shallowRef, watch, type ComputedRef } from 'vue'
import {
  enrolmentErrorMessage,
  exportParticipationReport,
  importEnrolmentRow,
  manageCourseEnrolment,
  parseEnrolmentImportId,
  readCourseEnrolments,
  readEnrolmentCandidates,
  sendAcademyCompanyInvitation,
  type CourseEnrolment,
  type EnrolmentCandidate,
  type EnrolmentStatus,
} from '~/lib/course-enrolments'
import { downloadJson } from '~/lib/csv-export'
import { invalidateDomainQueries } from '~/lib/query-client'
import { previewTable, tableError } from '~/lib/table-transfer'
import type { CourseWorkspace, WorkspaceContext } from '~/lib/course-workspace'

export interface UseCourseEnrolmentsOptions {
  ctx: ComputedRef<WorkspaceContext>
  room: ComputedRef<CourseWorkspace>
  disabled: ComputedRef<boolean>
}

export function useCourseEnrolments(options: UseCourseEnrolmentsOptions) {
  const { ctx, room, disabled } = options
  const enrolments = shallowRef<CourseEnrolment[]>([])
  const candidates = shallowRef<EnrolmentCandidate[]>([])
  const loading = ref(false)
  const candidatesLoading = ref(false)
  const busy = ref(false)
  const exporting = ref(false)
  const inviting = ref(false)
  const error = ref('')
  const notice = ref('')
  const candidateSearch = ref('')
  const reloadTick = ref(0)
  const importError = ref('')
  const importSummary = ref('')

  const allowed = computed(() => room.value.access.manager || room.value.access.client)
  const canInviteCompany = computed(
    () => room.value.academy && room.value.access.client && room.value.writable,
  )

  function invalidateEnrolmentCaches() {
    invalidateDomainQueries(`course-detail:${room.value.id}`, 'course-list:', 'course-readiness-batch:')
  }

  async function loadEnrolments() {
    const scope = ctx.value
    if (!allowed.value || scope.signal.aborted) return
    loading.value = true
    error.value = ''
    try {
      const list = await readCourseEnrolments(scope, room.value.id)
      if (!scope.signal.aborted) enrolments.value = list
    } catch {
      if (!scope.signal.aborted) error.value = 'Die Kursanmeldungen konnten nicht geladen werden.'
    } finally {
      if (!scope.signal.aborted) loading.value = false
    }
  }

  async function searchCandidates(query: string) {
    const scope = ctx.value
    if (!allowed.value || scope.signal.aborted) return
    candidateSearch.value = query
    candidatesLoading.value = true
    error.value = ''
    try {
      const list = await readEnrolmentCandidates(scope, room.value.id, query)
      if (!scope.signal.aborted) candidates.value = list
    } catch {
      if (!scope.signal.aborted) error.value = 'Teilnehmenden-Suche konnte nicht geladen werden.'
    } finally {
      if (!scope.signal.aborted) candidatesLoading.value = false
    }
  }

  async function changeStatus(userId: string, status: EnrolmentStatus): Promise<boolean> {
    if (disabled.value || busy.value || !allowed.value || !room.value.writable || ctx.value.signal.aborted) {
      return false
    }
    busy.value = true
    error.value = ''
    notice.value = ''
    try {
      await manageCourseEnrolment(ctx.value, room.value.id, userId, status)
      if (ctx.value.signal.aborted) return false
      notice.value = 'Kursanmeldung aktualisiert.'
      invalidateEnrolmentCaches()
      await Promise.all([loadEnrolments(), searchCandidates(candidateSearch.value)])
      return true
    } catch (err) {
      if (!ctx.value.signal.aborted) error.value = enrolmentErrorMessage(err)
      return false
    } finally {
      if (!ctx.value.signal.aborted) busy.value = false
    }
  }

  async function exportParticipationCsv() {
    if (exporting.value || ctx.value.signal.aborted) return
    exporting.value = true
    error.value = ''
    try {
      await exportParticipationReport(ctx.value, room.value.id)
      if (!ctx.value.signal.aborted) notice.value = 'Teilnahmebericht als CSV exportiert.'
    } catch {
      if (!ctx.value.signal.aborted) error.value = 'Teilnahmebericht konnte nicht exportiert werden.'
    } finally {
      if (!ctx.value.signal.aborted) exporting.value = false
    }
  }

  async function exportRosterJson() {
    if (exporting.value || ctx.value.signal.aborted) return
    exporting.value = true
    error.value = ''
    try {
      const fresh = await readCourseEnrolments(ctx.value, room.value.id)
      if (ctx.value.signal.aborted) return
      downloadJson(
        fresh.map(({ user_id, display_name, status }) => ({ user_id, display_name, status })),
        `course-enrolments-report-${room.value.id}.json`,
      )
      notice.value = 'Belegungsbericht als JSON exportiert.'
    } catch {
      if (!ctx.value.signal.aborted) error.value = 'Bericht konnte nicht exportiert werden.'
    } finally {
      if (!ctx.value.signal.aborted) exporting.value = false
    }
  }

  async function importParticipantsFile(file: File): Promise<boolean> {
    if (disabled.value || busy.value || !allowed.value || !room.value.writable || ctx.value.signal.aborted) {
      return false
    }
    importError.value = ''
    importSummary.value = ''
    busy.value = true
    try {
      const rows = await previewTable(file, ['luminovia_user_id'], (fields) => ({
        id: parseEnrolmentImportId(fields.luminovia_user_id ?? ''),
      }))
      let imported = 0
      for (const row of rows) {
        if (ctx.value.signal.aborted) return false
        await importEnrolmentRow(ctx.value, room.value.id, row.payload.id, row.key)
        imported++
      }
      if (ctx.value.signal.aborted) return false
      importSummary.value = `${imported} Teilnehmende verarbeitet.`
      invalidateEnrolmentCaches()
      await Promise.all([loadEnrolments(), searchCandidates(candidateSearch.value)])
      return true
    } catch (err) {
      if (!ctx.value.signal.aborted) importError.value = tableError(err)
      return false
    } finally {
      if (!ctx.value.signal.aborted) busy.value = false
    }
  }

  async function inviteCompanyParticipant(input: {
    email: string
    displayName: string
    idempotencyKey: string
  }): Promise<boolean> {
    if (disabled.value || inviting.value || !canInviteCompany.value || ctx.value.signal.aborted) {
      return false
    }
    inviting.value = true
    error.value = ''
    notice.value = ''
    try {
      await sendAcademyCompanyInvitation(ctx.value, room.value.id, {
        email: input.email,
        display_name: input.displayName,
        idempotency_key: input.idempotencyKey,
      })
      if (ctx.value.signal.aborted) return false
      notice.value = 'Einladung wurde angefragt.'
      return true
    } catch {
      if (!ctx.value.signal.aborted) {
        error.value = 'Die Einladung konnte nicht angefragt werden. Bitte Eingaben prüfen.'
      }
      return false
    } finally {
      if (!ctx.value.signal.aborted) inviting.value = false
    }
  }

  function refresh() {
    error.value = ''
    notice.value = ''
    importError.value = ''
    importSummary.value = ''
    reloadTick.value++
  }

  watch(
    [() => room.value.id, () => ctx.value.session.user.id, allowed, reloadTick],
    () => {
      if (allowed.value) void loadEnrolments()
    },
    { immediate: true },
  )

  return {
    enrolments,
    candidates,
    loading,
    candidatesLoading,
    busy,
    exporting,
    inviting,
    error,
    notice,
    importError,
    importSummary,
    allowed,
    canInviteCompany,
    loadEnrolments,
    searchCandidates,
    changeStatus,
    exportParticipationCsv,
    exportRosterJson,
    importParticipantsFile,
    inviteCompanyParticipant,
    refresh,
  }
}
