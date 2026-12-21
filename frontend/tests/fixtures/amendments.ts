import type { AssignmentChange, ChangeCandidate } from '../../app/lib/assignment-changes'
export const id = 'b1fdaeaa-8694-4a46-8761-99aa501e4966'
export const job = '3f3ec411-957f-46a1-a2e4-8a8ca8dd6e6c'
export const claim = '9bcc9631-f122-435c-8e11-362dec0073d3'
export const staff = '7850b13c-08b9-41aa-b216-80c4bfcb927a'
export const at = '2027-01-02T09:00:00Z'
export const original: AssignmentChange['original'] = {
  claim_id: claim,
  job_id: job,
  course_run_id: job,
  lecturer_id: staff,
  title: 'Temporärer Testkurs',
  time_zone: 'Europe/Berlin',
  delivery_type: 'online',
  location: 'https://example.invalid/course',
  scope: 'Basisangebot',
  amount: 250,
  total_amount: 500,
  currency: 'EUR',
  rate_unit: 'per_day',
  terms: 'Fällig in 14 Tagen',
  cancel: false,
  sessions: [{ starts_at: '2037-01-11T09:00:57.432Z', ends_at: '2037-01-11T12:00:31.001Z' }],
}
export const candidate: ChangeCandidate = {
  claim_id: claim,
  current: original,
  title: original.title,
  time_zone: original.time_zone,
  lecturer_name: 'Test',
  can_price: true,
  commissioned: false,
  schedule_editable: true,
}
export const change: AssignmentChange = {
  id,
  claim_id: claim,
  requester_id: staff,
  lecturer_id: staff,
  reason: 'Terminabstimmung',
  status: 'awaiting_response',
  version: 3,
  original,
  proposed: { ...original, scope: 'Erweitertes Angebot' },
  can_price: true,
  can_edit: false,
  can_submit: false,
  can_respond: true,
  can_apply: false,
  can_withdraw: false,
  manager_approved: true,
  lecturer_approved: false,
  created_at: at,
  updated_at: at,
  applied_at: null,
  events: [],
}
export const summary = {
  id,
  claim_id: claim,
  status: change.status,
  reason: change.reason,
  created_at: at,
  original: { job_id: job, title: original.title, time_zone: original.time_zone },
  proposed: { cancel: false },
  lecturer_name: 'Test',
  shared_schedule_only: false,
  shared_schedule: null,
  awaiting_coordination: false,
}
