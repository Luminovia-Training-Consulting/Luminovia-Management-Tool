import { z } from 'zod'
import type { ScopedRpc } from './scoped-rpc'
import { safeRandomUuid } from './random-uuid'

const id = z.uuid()
const instant = z.iso.datetime({ offset: true })

export const participantInvitationSchema = z.object({
  organisation_id: id,
  organisation_name: z.string(),
  version: z.number().int().positive(),
  source: z.enum(['luminovia_user_id', 'email']),
  expires_at: instant,
})

export type ParticipantInvitation = z.infer<typeof participantInvitationSchema>

export async function readMyParticipantInvitations(rpc: ScopedRpc): Promise<ParticipantInvitation[]> {
  const raw = await rpc('my_company_participant_invitations', {})
  return z.array(participantInvitationSchema).parse(raw)
}

export async function acceptParticipantInvitation(
  rpc: ScopedRpc,
  invitation: Pick<ParticipantInvitation, 'organisation_id' | 'version'>,
  requestId: string = safeRandomUuid(),
): Promise<{ status: string; organisation_id: string; version: number }> {
  const raw = await rpc('accept_company_participant_invitation', {
    p_organisation_id: id.parse(invitation.organisation_id),
    p_request_id: id.parse(requestId),
    p_expected_version: z.number().int().positive().parse(invitation.version),
  })
  return z
    .object({
      status: z.string(),
      organisation_id: id,
      version: z.number().int().positive(),
    })
    .parse(raw)
}
