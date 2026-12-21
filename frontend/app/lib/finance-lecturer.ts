import { z } from 'zod'
import type { FinanceRequest } from './finance-routes'
import { reportUntil } from './finance-reports'
import {
  staffLecturerFinanceAccountsSchema,
  staffLecturerFinanceAssignmentPageSchema,
  staffLecturerFinanceReportSchema,
  visibleLecturerFinance,
  visibleLecturerFinanceAssignments,
  type StaffLecturerFinanceAssignmentPage,
} from './finance-lecturer-schema'
type Period = { from: string; through: string }
export async function financeAccounts(request: FinanceRequest, search: string) {
  return staffLecturerFinanceAccountsSchema.parse(
    await request('staff_lecturer_finance_accounts', { p_search: z.string().trim().max(100).parse(search) }),
  )
}
export async function lecturerDetails(
  request: FinanceRequest,
  lecturer: string,
  period: Period,
  gross: boolean,
  all = false,
  previous?: StaffLecturerFinanceAssignmentPage,
) {
  if (!reportUntil(period.from, period.through) || (previous && !previous.next_cursor))
    throw new Error('invalid_selection')
  // The lecturer data source uses an inclusive end date, unlike analytics_report.
  const args = { p_lecturer_id: z.uuid().parse(lecturer), p_from: period.from, p_until: period.through }
  const items = previous ? [...previous.items] : []
  const claims = new Set(items.map((item) => item.claim_id))
  let cursor = previous?.next_cursor ?? null,
    summary = previous?.summary ?? null,
    canGross = gross && previous?.can_gross !== false
  do {
    const page = staffLecturerFinanceAssignmentPageSchema.parse(
      await request('staff_lecturer_finance_assignments', {
        ...args,
        ...(cursor && { p_after_at: cursor.at, p_after_claim_id: cursor.claim_id }),
      }),
    )
    if (
      Boolean(page.summary) === Boolean(cursor) ||
      (page.next_cursor && page.next_cursor.claim_id !== page.items.at(-1)?.claim_id)
    )
      throw new Error('invalid_assignment_page')
    canGross = canGross && page.can_gross !== false
    summary = summary ?? page.summary
    if (!summary) throw new Error('missing_assignment_summary')
    for (const item of page.items) {
      if (claims.has(item.claim_id)) throw new Error('duplicate_assignment')
      claims.add(item.claim_id)
      items.push(item)
    }
    cursor = page.next_cursor
    if (cursor ? items.length >= summary.assignments : items.length !== summary.assignments)
      throw new Error('changed_assignment_page')
  } while (all && cursor)
  // Recheck the report after pagination in case finance privileges changed.
  const data = staffLecturerFinanceReportSchema.parse(await request('staff_lecturer_finance_report', args))
  if (data.lecturer.id !== lecturer) throw new Error('wrong_lecturer')
  const report = visibleLecturerFinance(data, canGross)
  const assignments = visibleLecturerFinanceAssignments(
    { items, summary, next_cursor: cursor, can_gross: report.can_gross },
    report.can_gross,
  )
  return { report, assignments }
}
