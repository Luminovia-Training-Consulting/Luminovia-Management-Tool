import { z } from 'zod'
import { scopedRpc, type RequestContext } from './scoped-rpc'
import { assertCurrent } from './portal-setup'
import {
  assignmentCustomerSettingsSchema,
  organisationAssignmentCustomerSettingsSchema,
} from '../../shared/settings/assignment-customer-settings-schema'
export type CustomerVisibility = z.infer<typeof organisationAssignmentCustomerSettingsSchema>
export async function customerVisibility(ctx: RequestContext, company?: string, change?: CustomerVisibility) {
  if (
    !ctx.permissions.includes('jobs.manage') ||
    (company !== undefined && !ctx.permissions.includes('organisations.manage'))
  )
    throw new Error('denied')
  const params = company === undefined ? {} : { p_organisation_id: z.uuid().parse(company) }
  const schema =
    company === undefined ? assignmentCustomerSettingsSchema : organisationAssignmentCustomerSettingsSchema
  const route = (change ? 'save_' : '') + (company ? 'organisation_' : '') + 'assignment_customer_settings'
  if (change) schema.parse(change)
  const result = schema.parse(
    await scopedRpc(
      ctx,
      route,
      change
        ? {
            ...params,
            p_mode: change.mode,
            p_lead_hours: change.lead_hours,
            p_expected_revision: change.revision,
          }
        : params,
    ),
  )
  await assertCurrent(ctx.client, ctx.session)
  ctx.signal.throwIfAborted()
  if (
    change &&
    (result.mode !== change.mode ||
      result.lead_hours !== change.lead_hours ||
      result.revision !== change.revision + 1)
  )
    throw new Error('changed')
  return result
}
