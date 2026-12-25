import type { TabsItem } from '@nuxt/ui'

export const courseWorkspaceAllowedSections = [
  'dates',
  'jobs',
  'delivery',
  'materials',
  'teaching',
  'assignments',
  'submissions',
  'exams',
  'enrolments',
  'gradebook',
  'completion',
  'evaluations',
  'lti',
] as const

/** The learning-management tabs only make sense while the installation offers an LMS. */
export const courseWorkspaceLmsTabs = [
  'teaching',
  'assignments',
  'submissions',
  'exams',
  'enrolments',
  'gradebook',
  'completion',
  'evaluations',
  'lti',
]

export function buildCourseWorkspaceTabs(
  sessionCount: number,
  jobCount: number,
  lmsAvailable: boolean,
): TabsItem[] {
  return [
    { value: 'overview', label: 'Übersicht', slot: 'overview' },
    { value: 'dates', label: `Termine (${sessionCount})`, slot: 'dates' },
    { value: 'jobs', label: `Aufträge (${jobCount})`, slot: 'jobs' },
    { value: 'materials', label: 'Materialien', slot: 'materials' },
    { value: 'delivery', label: 'Ort & Zugang', slot: 'delivery' },
    { value: 'teaching', label: 'Unterricht', slot: 'teaching' },
    { value: 'assignments', label: 'Aufgaben', slot: 'assignments' },
    { value: 'submissions', label: 'Abgaben', slot: 'submissions' },
    { value: 'exams', label: 'Prüfungen', slot: 'exams' },
    { value: 'enrolments', label: 'Teilnehmende', slot: 'enrolments' },
    { value: 'gradebook', label: 'Notenbuch', slot: 'gradebook' },
    { value: 'completion', label: 'Abschluss', slot: 'completion' },
    { value: 'evaluations', label: 'Evaluation', slot: 'evaluations' },
    { value: 'lti', label: 'Externe Tools', slot: 'lti' },
  ].filter((tab) => lmsAvailable || !courseWorkspaceLmsTabs.includes(tab.value))
}
