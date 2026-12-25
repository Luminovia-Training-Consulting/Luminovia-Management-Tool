import { shallowRef } from 'vue'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import {
  decideCompanyLecturer,
  readCompanyLecturerDecisions,
  readCompanyRejectedLecturers,
  releaseCompanyRejection,
  type CompanyLecturerDecision,
  type CompanyRejectedLecturer,
} from '~/lib/company-lecturer-decisions'
import { blockLecturerForCompany } from '~/lib/company-roster'
import type { CourseDetail } from '~/lib/course-library'
import { fetchPortalQuery } from '~/lib/query-client'
import { scopedRpc } from '~/lib/scoped-rpc'

export type CourseJobDecisionState = {
  decisions?: CompanyLecturerDecision[]
  rejected?: CompanyRejectedLecturer[]
  loading: boolean
  busy: boolean
  error: string
  notice: string
}

export function useCourseWorkspaceDecisions(
  getCourse: () => CourseDetail,
  invalidateCaches: (jobId?: string) => void,
  onReload: () => void,
) {
  const portal = usePortal()
  const { permissions, session } = usePortalAuth()
  const decisionStates = shallowRef<Record<string, CourseJobDecisionState>>({})
  let decisionController: AbortController | undefined

  function resetDecisions() {
    decisionController?.abort()
    decisionController = undefined
    decisionStates.value = {}
  }

  function stateFor(jobId: string): CourseJobDecisionState {
    return decisionStates.value[jobId] ?? { loading: false, busy: false, error: '', notice: '' }
  }

  function patchDecisionState(jobId: string, patch: Partial<CourseJobDecisionState>) {
    decisionStates.value = {
      ...decisionStates.value,
      [jobId]: { ...stateFor(jobId), ...patch },
    }
  }

  function decisionContext() {
    const current = session.value
    if (!portal || !current) return undefined
    decisionController ??= new AbortController()
    return {
      client: portal,
      session: current,
      signal: decisionController.signal,
      permissions: permissions.value,
    }
  }

  async function loadDecisions(jobId: string, preserveNotice = false) {
    const ctx = decisionContext()
    if (!ctx) return
    patchDecisionState(jobId, { loading: true, error: '', ...(preserveNotice ? {} : { notice: '' }) })
    try {
      const [decisions, rejected] = await fetchPortalQuery(
        {
          userId: ctx.session.user.id,
          key: `course-lecturer-decisions:${jobId}`,
          ttlMs: 25_000,
          force: preserveNotice,
          signal: ctx.signal,
        },
        (sharedSignal) =>
          Promise.all([
            readCompanyLecturerDecisions({ ...ctx, signal: sharedSignal }, jobId),
            readCompanyRejectedLecturers({ ...ctx, signal: sharedSignal }, jobId),
          ]),
      )
      if (ctx.signal.aborted) return
      patchDecisionState(jobId, { decisions, rejected, loading: false })
    } catch {
      if (!ctx.signal.aborted) {
        patchDecisionState(jobId, {
          loading: false,
          error: 'Dozentenentscheidungen konnten nicht geladen werden.',
        })
      }
    }
  }

  async function submitDecision(
    jobId: string,
    claimId: string,
    decision: 'accepted' | 'rejected',
    options?: { block: boolean; lecturerId: string; lecturerName: string },
  ) {
    const ctx = decisionContext()
    if (!ctx || stateFor(jobId).busy) return
    patchDecisionState(jobId, { busy: true, error: '', notice: '' })
    try {
      await decideCompanyLecturer(ctx, claimId, decision)
      if (ctx.signal.aborted) return
      let blockSuffix = ''
      const organisationId = getCourse().organisation_id
      if (decision === 'rejected' && options?.block && organisationId) {
        try {
          const outcome = await blockLecturerForCompany(
            (route, ...args) => scopedRpc(ctx, route, ...args),
            organisationId,
            options.lecturerId,
            options.lecturerName,
          )
          if (outcome === 'blocked') blockSuffix = ' Die Lehrkraft wurde auch für weitere Kurse gesperrt.'
          else if (outcome === 'already_blocked') {
            blockSuffix = ' Die Lehrkraft war bereits für weitere Kurse gesperrt.'
          } else {
            blockSuffix =
              ' Hinweis: Die Sperre für weitere Kurse konnte hier nicht gesetzt werden (bitte unter Unternehmen → Dozenten & Sperren prüfen).'
          }
        } catch {
          blockSuffix =
            ' Hinweis: Die Sperre für weitere Kurse konnte hier nicht gesetzt werden (bitte unter Unternehmen → Dozenten & Sperren prüfen).'
        }
      }
      if (ctx.signal.aborted) return
      await loadDecisions(jobId, true)
      if (ctx.signal.aborted) return
      const updated = stateFor(jobId).decisions?.find((item) => item.claim_id === claimId)
      const notice =
        decision === 'accepted'
          ? 'Lehrkraft wurde akzeptiert.'
          : updated?.status === 'review_required'
            ? 'Für diese Zuweisung bestehen bereits Rechnungen. Die Finanzprüfung zur Entfernung wurde ausgelöst.' +
              blockSuffix
            : 'Lehrkraft wurde entfernt.' + blockSuffix
      patchDecisionState(jobId, { busy: false, notice })
      invalidateCaches(jobId)
      onReload()
    } catch {
      if (!ctx.signal.aborted) {
        patchDecisionState(jobId, {
          busy: false,
          error: 'Entscheidung konnte nicht gespeichert werden. Bitte aktuellen Stand prüfen.',
        })
      }
    }
  }

  async function undoRejection(jobId: string, claimId: string) {
    const ctx = decisionContext()
    if (!ctx || stateFor(jobId).busy) return
    patchDecisionState(jobId, { busy: true, error: '', notice: '' })
    try {
      await releaseCompanyRejection(ctx, claimId)
      if (ctx.signal.aborted) return
      patchDecisionState(jobId, { busy: false, notice: 'Ablehnung wurde aufgehoben.' })
      await loadDecisions(jobId, true)
      invalidateCaches(jobId)
      onReload()
    } catch {
      if (!ctx.signal.aborted) {
        patchDecisionState(jobId, {
          busy: false,
          error: 'Ablehnung konnte nicht aufgehoben werden. Bitte aktuellen Stand prüfen.',
        })
      }
    }
  }

  return {
    stateFor,
    loadDecisions,
    submitDecision,
    undoRejection,
    resetDecisions,
  }
}
