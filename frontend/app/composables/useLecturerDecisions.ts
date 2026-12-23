import { onScopeDispose, shallowRef, watch } from 'vue'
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
import { scopedRpc } from '~/lib/scoped-rpc'

export type JobDecisionState = {
  decisions?: CompanyLecturerDecision[]
  rejected?: CompanyRejectedLecturer[]
  loading: boolean
  busy: boolean
  error: string
  notice: string
}

const blockFailed =
  ' Hinweis: Die Sperre für weitere Kurse konnte hier nicht gesetzt werden (bitte unter Unternehmen → Dozenten & Sperren prüfen).'

/** Company-side lecturer decisions keyed by job; state resets with the session or scope key. */
export function useLecturerDecisions(
  scopeKey: () => string | undefined,
  organisationId: () => string | null | undefined,
  onChanged: () => void,
) {
  const portal = usePortal()
  const { permissions, session } = usePortalAuth()
  const states = shallowRef<Record<string, JobDecisionState>>({})
  let controller: AbortController | undefined

  function reset() {
    controller?.abort()
    controller = undefined
    states.value = {}
  }
  watch([scopeKey, () => session.value?.access_token], reset)
  onScopeDispose(reset)

  function stateFor(jobId: string): JobDecisionState {
    return states.value[jobId] ?? { loading: false, busy: false, error: '', notice: '' }
  }
  function patch(jobId: string, value: Partial<JobDecisionState>) {
    states.value = { ...states.value, [jobId]: { ...stateFor(jobId), ...value } }
  }
  function context() {
    const current = session.value
    if (!portal || !current) return undefined
    controller ??= new AbortController()
    return { client: portal, session: current, signal: controller.signal, permissions: permissions.value }
  }

  async function load(jobId: string, preserveNotice = false) {
    const ctx = context()
    if (!ctx) return
    patch(jobId, { loading: true, error: '', ...(preserveNotice ? {} : { notice: '' }) })
    try {
      const [decisions, rejected] = await Promise.all([
        readCompanyLecturerDecisions(ctx, jobId),
        readCompanyRejectedLecturers(ctx, jobId),
      ])
      if (!ctx.signal.aborted) patch(jobId, { decisions, rejected, loading: false })
    } catch {
      if (!ctx.signal.aborted)
        patch(jobId, { loading: false, error: 'Dozentenentscheidungen konnten nicht geladen werden.' })
    }
  }

  async function decide(
    jobId: string,
    claimId: string,
    decision: 'accepted' | 'rejected',
    options?: { block: boolean; lecturerId: string; lecturerName: string },
  ) {
    const ctx = context()
    if (!ctx || stateFor(jobId).busy) return
    patch(jobId, { busy: true, error: '', notice: '' })
    try {
      await decideCompanyLecturer(ctx, claimId, decision)
      if (ctx.signal.aborted) return
      let suffix = ''
      const organisation = organisationId()
      if (decision === 'rejected' && options?.block && organisation) {
        try {
          const outcome = await blockLecturerForCompany(
            (route, ...args) => scopedRpc(ctx, route, ...args),
            organisation,
            options.lecturerId,
            options.lecturerName,
          )
          if (outcome === 'blocked') suffix = ' Die Lehrkraft wurde auch für weitere Kurse gesperrt.'
          else if (outcome === 'already_blocked')
            suffix = ' Die Lehrkraft war bereits für weitere Kurse gesperrt.'
          else suffix = blockFailed
        } catch {
          suffix = blockFailed
        }
      }
      if (ctx.signal.aborted) return
      await load(jobId, true)
      if (ctx.signal.aborted) return
      const updated = stateFor(jobId).decisions?.find((item) => item.claim_id === claimId)
      const notice =
        decision === 'accepted'
          ? 'Lehrkraft wurde akzeptiert.'
          : updated?.status === 'review_required'
            ? 'Für diese Zuweisung bestehen bereits Rechnungen. Die Finanzprüfung zur Entfernung wurde ausgelöst.' +
              suffix
            : 'Lehrkraft wurde entfernt.' + suffix
      patch(jobId, { busy: false, notice })
      onChanged()
    } catch {
      if (!ctx.signal.aborted)
        patch(jobId, {
          busy: false,
          error: 'Entscheidung konnte nicht gespeichert werden. Bitte aktuellen Stand prüfen.',
        })
    }
  }

  async function undo(jobId: string, claimId: string) {
    const ctx = context()
    if (!ctx || stateFor(jobId).busy) return
    patch(jobId, { busy: true, error: '', notice: '' })
    try {
      await releaseCompanyRejection(ctx, claimId)
      if (ctx.signal.aborted) return
      patch(jobId, { busy: false, notice: 'Ablehnung wurde aufgehoben.' })
      await load(jobId, true)
      onChanged()
    } catch {
      if (!ctx.signal.aborted)
        patch(jobId, {
          busy: false,
          error: 'Ablehnung konnte nicht aufgehoben werden. Bitte aktuellen Stand prüfen.',
        })
    }
  }

  return { stateFor, load, decide, undo }
}
