import { z } from 'zod'
import { scopedRpc, type RequestContext } from './scoped-rpc'

const id = z.uuid()
const instant = z.iso.datetime({ offset: true })

export const companyLecturerDecisionSchema = z.object({
  claim_id: id,
  lecturer_id: id,
  lecturer_name: z.string(),
  status: z.enum(['pending', 'accepted', 'rejected', 'auto_accepted', 'review_required']),
  deadline: instant,
  can_reject: z.boolean().nullable(),
})

export const companyRejectedLecturerSchema = z.object({
  claim_id: id,
  lecturer_name: z.string(),
})

export type CompanyLecturerDecision = z.infer<typeof companyLecturerDecisionSchema>
export type CompanyRejectedLecturer = z.infer<typeof companyRejectedLecturerSchema>

export async function readCompanyLecturerDecisions(
  ctx: RequestContext,
  jobId: string,
): Promise<CompanyLecturerDecision[]> {
  const raw = await scopedRpc(ctx, 'company_lecturer_decisions', { p_job_id: id.parse(jobId) })
  return z.array(companyLecturerDecisionSchema).parse(raw)
}

export async function readCompanyRejectedLecturers(
  ctx: RequestContext,
  jobId: string,
): Promise<CompanyRejectedLecturer[]> {
  const raw = await scopedRpc(ctx, 'company_rejected_lecturers', { p_job: id.parse(jobId) })
  return z.array(companyRejectedLecturerSchema).parse(raw)
}

export async function decideCompanyLecturer(
  ctx: RequestContext,
  claimId: string,
  decision: 'accepted' | 'rejected',
): Promise<void> {
  await scopedRpc(ctx, 'decide_company_lecturer', {
    p_claim_id: id.parse(claimId),
    p_decision: decision,
  })
}

export async function releaseCompanyRejection(ctx: RequestContext, claimId: string): Promise<void> {
  await scopedRpc(ctx, 'release_company_rejection', { p_claim: id.parse(claimId) })
}
