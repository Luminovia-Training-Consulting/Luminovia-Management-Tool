import {
  preferences,
  requirements,
  teachingLanguageCodes,
  type LecturerPreferences,
  type JobMatchingRequirements,
} from '../../shared/jobs/matching'
import type { ScopedRpc } from './scoped-rpc'
export {
  teachingFormats,
  teachingLanguageCodes,
  type LecturerPreferences,
  type JobMatchingRequirements,
} from '../../shared/jobs/matching'
export const formatLabel = { online: 'Online', onsite: 'Vor Ort', hybrid: 'Hybrid' }
export const weekdays = ['Montag', 'Dienstag', 'Mittwoch', 'Donnerstag', 'Freitag', 'Samstag', 'Sonntag']
export async function lecturerPreferences(rpc: ScopedRpc) {
  return preferences.parse(await rpc('own_lecturer_matching_preferences', {}))
}
export async function updatePreferences(
  rpc: ScopedRpc,
  previous: LecturerPreferences,
  values: LecturerPreferences,
  languages: string,
) {
  const { version, ...payload } = preferences.parse({
    ...values,
    teaching_languages: teachingLanguageCodes(languages),
  })
  const { teaching_start: start, teaching_end: end } = payload
  if (version !== previous.version || Boolean(start) !== Boolean(end) || (start && end && start >= end))
    throw new Error('invalid_window')
  const result = preferences.parse(
    await rpc('save_lecturer_matching_preferences', {
      p_expected_version: previous.version,
      p_payload: payload,
    }),
  )
  if (result.version <= version) throw new Error('conflict')
  return result
}
export async function matchingRequirements(rpc: ScopedRpc, job: string) {
  return requirements.parse(await rpc('job_matching_requirements', { p_job_id: job }))
}
export async function saveRequirements(
  rpc: ScopedRpc,
  job: string,
  previous: JobMatchingRequirements,
  values: JobMatchingRequirements,
  languages: string,
) {
  if ((!previous.can_edit && !previous.can_admin_override) || previous.version !== values.version)
    throw new Error('conflict')
  const { qualification_topics, teaching_languages, document_evidence_required } = requirements.parse({
    ...values,
    teaching_languages: teachingLanguageCodes(languages),
  })
  if (
    (document_evidence_required && !qualification_topics.length) ||
    new Set(qualification_topics).size !== qualification_topics.length
  )
    throw new Error('missing_topic')
  const next = requirements.parse(
    await rpc('save_job_matching_requirements', {
      p_job_id: job,
      p_expected_version: previous.version,
      p_payload: { qualification_topics, teaching_languages, document_evidence_required },
      p_admin_override: !previous.can_edit && Boolean(previous.can_admin_override),
    }),
  )
  if (next.version <= previous.version) throw new Error('conflict')
  return next
}
export function toggleOption<T>(values: T[], value: T) {
  return values.includes(value) ? values.filter((v) => v !== value) : [...values, value]
}
