import { computed, onScopeDispose, ref, shallowRef, watch } from 'vue'
import { z } from 'zod'
import type { ActiveCompany, CompanyContext } from '~/lib/company-directory'
import {
  assignParticipantCourses,
  classifyParticipantError,
  readAssignableCourses,
  setParticipantClass,
  setParticipantReference,
  type AssignableCourse,
  type ManagedParticipant,
  type ParticipantClassOption,
} from '~/lib/company-participants'
import { readPublishedExamResults, type ExamResults } from '~/lib/course-exams'
import { scopedRpc } from '~/lib/scoped-rpc'
import { selectItem } from '~/lib/select-items'

export const COMPANY_COURSE_ASSIGNMENT_LIMIT = 50
export const COMPANY_REFERENCE_LIMIT = 64

const uuid = z.uuid()
const instant = z.iso.datetime({ offset: true })

export const companyParticipantOverviewItemSchema = z.object({
  run_id: uuid,
  title: z.string(),
  time_zone: z.string(),
  starts_at: instant.nullable(),
  ends_at: instant.nullable(),
  status: z.string().nullable(),
  session_count: z.number().int().nonnegative(),
  present_count: z.number().int().nonnegative(),
  absent_count: z.number().int().nonnegative(),
  excused_count: z.number().int().nonnegative(),
})

export const companyParticipantOverviewSchema = z.object({
  items: z.array(companyParticipantOverviewItemSchema),
  has_more: z.boolean(),
})

export const companyParticipantHistoryItemSchema = z.object({
  id: z.string(),
  kind: z.string(),
  occurred_at: instant,
})

export const companyParticipantHistorySchema = z.object({
  items: z.array(companyParticipantHistoryItemSchema),
  has_more: z.boolean(),
})

export type ParticipantOverviewItem = z.infer<typeof companyParticipantOverviewItemSchema>
export type ParticipantHistoryItem = z.infer<typeof companyParticipantHistoryItemSchema>

export const historyKindLabels: Record<string, string> = {
  email_invite_requested: 'E-Mail-Einladung angefragt',
  user_id_link_requested: 'Verknüpfung per User-ID angefragt',
  association_confirmed: 'Verknüpfung angenommen',
  association_removed: 'Verknüpfung entfernt',
  reference_changed: 'Unternehmensreferenz geändert',
  course_enrolment_changed: 'Kurseinschreibung aktualisiert',
}

export const enrolmentStatusLabels: Record<string, string> = {
  enrolled: 'Eingeschrieben',
  completed: 'Abgeschlossen',
  removed: 'Teilnahme beendet',
}

export function participantEnrolmentColor(status: string | null): 'success' | 'info' | 'neutral' {
  if (status === 'completed') return 'success'
  if (status === 'enrolled') return 'info'
  return 'neutral'
}

export function formatParticipantRange(
  start: string | null,
  end: string | null,
  zone: string,
  formatDateTime: (value: string, timeZone?: string) => string,
  formatDate: (value: string) => string,
): string {
  if (!start) return zone
  try {
    const startText = formatDateTime(start, zone)
    return end ? `${startText} – ${formatDateTime(end, zone)} · ${zone}` : `${startText} · ${zone}`
  } catch {
    return end ? `${formatDate(start)} – ${formatDate(end)}` : formatDate(start)
  }
}

export const DRAWER_UI = {
  outline: { size: 'sm', color: 'neutral', variant: 'outline' },
  outlineStart: { size: 'sm', color: 'neutral', variant: 'outline', class: 'justify-self-start' },
  linkBtn: { variant: 'link', color: 'primary', class: 'p-0 text-sm font-medium wrap-anywhere' },
  smBadge: { variant: 'subtle', size: 'sm' },
  errAlert: { color: 'error', variant: 'subtle', role: 'alert' },
  card: 'grid gap-3 rounded-xl border border-hairline p-4',
} as const

export function buildParticipantHeaderBadges(p?: ManagedParticipant) {
  if (!p) return []
  return [
    {
      label: p.luminovia_user_id,
      color: 'neutral' as const,
      variant: 'outline' as const,
      class: 'tabular-nums',
    },
    ...(p.class_name ? [{ label: p.class_name, color: 'neutral' as const, variant: 'soft' as const }] : []),
    ...(p.company_reference
      ? [{ label: p.company_reference, color: 'info' as const, variant: 'subtle' as const }]
      : []),
  ]
}

export function formatParticipantOccurred(
  value: string,
  formatDateTime: (value: string, timeZone?: string) => string,
): string {
  try {
    return formatDateTime(value)
  } catch {
    return value
  }
}

export function buildParticipantDrawerView(
  d: ReturnType<typeof useCompanyParticipantDetail>,
  participant: ManagedParticipant | undefined,
  classes: readonly ParticipantClassOption[],
  formatDateTime: (value: string, timeZone?: string) => string,
  formatDate: (value: string) => string,
) {
  const range = (s: string | null, e: string | null, z: string) =>
    formatParticipantRange(s, e, z, formatDateTime, formatDate)
  return {
    badges: buildParticipantHeaderBadges(participant),
    classItems: [selectItem('Keine Klasse', ''), ...classes.map((i) => selectItem(i.name, i.id))],
    assignToggle: {
      size: 'sm' as const,
      variant: d.assignOpen.value ? ('outline' as const) : ('solid' as const),
      color: d.assignOpen.value ? ('neutral' as const) : ('primary' as const),
      icon: d.assignOpen.value ? 'i-lucide-arrow-left' : 'i-lucide-book-plus',
      label: d.assignOpen.value ? 'Zurück zur Übersicht' : 'Kurse zuweisen',
      disabled: d.busy.value,
    },
    overviewRows: d.overviewItems.value.map((i) => ({
      key: i.run_id,
      link: { ...DRAWER_UI.linkBtn, to: d.courseHref(i.run_id), label: i.title },
      badge: i.status
        ? {
            ...DRAWER_UI.smBadge,
            color: participantEnrolmentColor(i.status),
            label: enrolmentStatusLabels[i.status] ?? i.status,
          }
        : null,
      when: range(i.starts_at, i.ends_at, i.time_zone),
      counts: `${i.present_count} anwesend · ${i.absent_count} abwesend · ${i.excused_count} entschuldigt · ${i.session_count} Termine`,
    })),
    assignRows: d.assignCourses.value.map((c) => ({
      runId: c.run_id,
      title: c.title,
      when: range(c.starts_at, c.ends_at, c.time_zone),
      checked: d.assignSelected.value.includes(c.run_id),
      disabled: d.isCourseDisabled(c.run_id),
    })),
    examRows: (d.examResults.value?.results ?? []).map((r) => ({
      key: `${r.run_id}-${r.title}`,
      link: { ...DRAWER_UI.linkBtn, to: d.courseHref(r.run_id, true), label: `${r.course} · ${r.title}` },
      badge: {
        ...DRAWER_UI.smBadge,
        color: r.passed ? ('success' as const) : ('error' as const),
        class: 'tabular-nums',
        label: `${r.score} % · ${r.passed ? 'Bestanden' : 'Nicht bestanden'}`,
      },
    })),
    historyRows: d.historyItems.value.map((e) => ({
      id: e.id,
      label: historyKindLabels[e.kind] ?? e.kind,
      at: e.occurred_at,
      text: formatParticipantOccurred(e.occurred_at, formatDateTime),
    })),
  }
}

export function useCompanyParticipantDetail(options: {
  getCtx: () => CompanyContext
  getCompany: () => ActiveCompany
  getParticipant: () => ManagedParticipant | undefined
  isOpen: () => boolean
  isLmsEnabled: () => boolean
  getConfig: () => { supabaseUrl: string; supabasePublishableKey: string }
  onUpdated: () => void
}) {
  const referenceDraft = shallowRef<{ value: string; version: number } | null>(null)
  const referenceSaving = ref(false)
  const referenceNotice = ref('')
  const referenceError = ref('')

  const classDraft = shallowRef<{ value: string; version: number } | null>(null)
  const classSaving = ref(false)
  const classNotice = ref('')
  const classError = ref('')

  const overviewItems = shallowRef<ParticipantOverviewItem[]>([])
  const overviewHasMore = ref(false)
  const overviewLoading = ref(false)
  const overviewError = ref(false)

  const historyItems = shallowRef<ParticipantHistoryItem[]>([])
  const historyHasMore = ref(false)
  const historyLoading = ref(false)
  const historyError = ref(false)

  const assignOpen = ref(false)
  const assignSearch = ref('')
  const assignCourses = shallowRef<AssignableCourse[]>([])
  const assignHasMore = ref(false)
  const assignLoading = ref(false)
  const assignSaving = ref(false)
  const assignSelected = shallowRef<string[]>([])
  const assignError = ref('')
  const assignNotice = ref('')

  const examsOpen = ref(false)
  const examsLoading = ref(false)
  const examsError = ref(false)
  const examResults = shallowRef<ExamResults | null>(null)

  let detailController: AbortController | undefined

  function resetAll() {
    detailController?.abort()
    detailController = undefined
    referenceDraft.value = null
    referenceSaving.value = false
    referenceNotice.value = ''
    referenceError.value = ''
    classDraft.value = null
    classSaving.value = false
    classNotice.value = ''
    classError.value = ''
    overviewItems.value = []
    overviewHasMore.value = false
    overviewLoading.value = false
    overviewError.value = false
    historyItems.value = []
    historyHasMore.value = false
    historyLoading.value = false
    historyError.value = false
    assignOpen.value = false
    assignSearch.value = ''
    assignCourses.value = []
    assignHasMore.value = false
    assignLoading.value = false
    assignSaving.value = false
    assignSelected.value = []
    assignError.value = ''
    assignNotice.value = ''
    examsOpen.value = false
    examsLoading.value = false
    examsError.value = false
    examResults.value = null
  }

  function activeSignal(): AbortSignal {
    if (!detailController || detailController.signal.aborted) {
      detailController = new AbortController()
    }
    return detailController.signal
  }

  const busy = computed(() => referenceSaving.value || classSaving.value || assignSaving.value)
  const referenceValue = computed(
    () => referenceDraft.value?.value ?? options.getParticipant()?.company_reference ?? '',
  )
  const referenceStale = computed(() => {
    const person = options.getParticipant()
    return Boolean(referenceDraft.value && person && referenceDraft.value.version !== person.version)
  })
  const referenceChanged = computed(() => {
    const person = options.getParticipant()
    return Boolean(
      person &&
      referenceDraft.value &&
      !referenceStale.value &&
      (referenceDraft.value.value.trim() || null) !== person.company_reference,
    )
  })

  const classValue = computed(() => classDraft.value?.value ?? options.getParticipant()?.class_id ?? '')
  const classStale = computed(() => {
    const person = options.getParticipant()
    return Boolean(classDraft.value && person && classDraft.value.version !== person.version)
  })
  const classChanged = computed(() => {
    const person = options.getParticipant()
    return Boolean(
      person && classDraft.value && !classStale.value && (classDraft.value.value || null) !== person.class_id,
    )
  })

  function setReferenceInput(value: string) {
    const person = options.getParticipant()
    if (!person) return
    referenceNotice.value = ''
    referenceError.value = ''
    referenceDraft.value = { value, version: referenceDraft.value?.version ?? person.version }
  }

  function setClassInput(value: string) {
    const person = options.getParticipant()
    if (!person) return
    classNotice.value = ''
    classError.value = ''
    classDraft.value = { value, version: person.version }
  }

  async function saveReference() {
    const person = options.getParticipant()
    if (!person || !referenceDraft.value || referenceStale.value || !referenceChanged.value) return
    referenceSaving.value = true
    referenceNotice.value = ''
    referenceError.value = ''
    const signal = activeSignal()
    try {
      const trimmed = referenceDraft.value.value.trim() || null
      await setParticipantReference({ ...options.getCtx(), signal }, options.getCompany(), person, trimmed)
      if (signal.aborted) return
      referenceDraft.value = null
      referenceNotice.value = trimmed ? 'Referenz gespeichert.' : 'Referenz entfernt.'
      options.onUpdated()
      void loadHistory(false)
    } catch (error) {
      if (signal.aborted) return
      const kind = classifyParticipantError(error)
      referenceError.value =
        kind === 'conflict'
          ? 'Die Mitgliedschaft wurde inzwischen geändert. Bitte übernimm den aktuellen Stand.'
          : 'Die Referenz konnte nicht gespeichert werden. Prüfe, ob sie bereits vergeben ist.'
      options.onUpdated()
    } finally {
      if (!signal.aborted) referenceSaving.value = false
    }
  }

  async function saveClass() {
    const person = options.getParticipant()
    if (!person || !classDraft.value || classStale.value || !classChanged.value) return
    classSaving.value = true
    classNotice.value = ''
    classError.value = ''
    const signal = activeSignal()
    try {
      await setParticipantClass(
        { ...options.getCtx(), signal },
        options.getCompany(),
        person,
        classDraft.value.value || null,
      )
      if (signal.aborted) return
      classDraft.value = null
      classNotice.value = 'Klassenzuordnung gespeichert.'
      options.onUpdated()
      void loadHistory(false)
    } catch {
      if (signal.aborted) return
      classError.value = 'Klassenzuordnung konnte nicht gespeichert werden.'
      options.onUpdated()
    } finally {
      if (!signal.aborted) classSaving.value = false
    }
  }

  async function loadOverview(append: boolean) {
    const person = options.getParticipant()
    if (!person || overviewLoading.value) return
    overviewLoading.value = true
    overviewError.value = false
    const offset = append ? overviewItems.value.length : 0
    const signal = activeSignal()
    try {
      const raw = await scopedRpc({ ...options.getCtx(), signal }, 'company_participant_overview', {
        p_organisation_id: options.getCompany().id,
        p_user_id: person.user_id,
        p_limit: 30,
        p_offset: offset,
      })
      if (signal.aborted) return
      const page = companyParticipantOverviewSchema.parse(raw)
      overviewItems.value = append ? [...overviewItems.value, ...page.items] : page.items
      overviewHasMore.value = page.has_more
    } catch {
      if (!signal.aborted) overviewError.value = true
    } finally {
      if (!signal.aborted) overviewLoading.value = false
    }
  }

  async function loadHistory(append: boolean) {
    if (historyLoading.value) return
    historyLoading.value = true
    historyError.value = false
    const last = append ? historyItems.value.at(-1) : undefined
    const signal = activeSignal()
    try {
      const raw = await scopedRpc({ ...options.getCtx(), signal }, 'company_participant_history', {
        p_organisation_id: options.getCompany().id,
        p_before_at: last?.occurred_at ?? null,
        p_before_id: last?.id ?? null,
        p_limit: 20,
      })
      if (signal.aborted) return
      const page = companyParticipantHistorySchema.parse(raw)
      historyItems.value = append ? [...historyItems.value, ...page.items] : page.items
      historyHasMore.value = page.has_more
    } catch {
      if (!signal.aborted) historyError.value = true
    } finally {
      if (!signal.aborted) historyLoading.value = false
    }
  }

  async function loadAssignable(query = assignSearch.value, append = false) {
    const person = options.getParticipant()
    if (!person || !options.isLmsEnabled() || assignLoading.value) return
    assignLoading.value = true
    assignError.value = ''
    const offset = append ? assignCourses.value.length : 0
    const signal = activeSignal()
    try {
      const page = await readAssignableCourses(
        { ...options.getCtx(), signal },
        options.getCompany(),
        person.user_id,
        query,
        offset,
      )
      if (signal.aborted) return
      assignCourses.value = append ? [...assignCourses.value, ...page.items] : page.items
      assignHasMore.value = page.has_more
    } catch {
      if (!signal.aborted) assignError.value = 'Verfügbare Kurse konnten nicht geladen werden.'
    } finally {
      if (!signal.aborted) assignLoading.value = false
    }
  }

  function openAssign() {
    assignOpen.value = true
    assignError.value = ''
    assignNotice.value = ''
    assignSelected.value = []
    assignSearch.value = ''
    void loadAssignable('', false)
  }

  function toggleAssignCourse(runId: string, checked: boolean) {
    assignError.value = ''
    if (checked) {
      if (assignSelected.value.length >= COMPANY_COURSE_ASSIGNMENT_LIMIT) return
      if (!assignSelected.value.includes(runId)) assignSelected.value = [...assignSelected.value, runId]
    } else {
      assignSelected.value = assignSelected.value.filter((id) => id !== runId)
    }
  }

  async function submitAssignment() {
    const person = options.getParticipant()
    if (!person || !assignSelected.value.length || assignSaving.value) return
    assignSaving.value = true
    assignError.value = ''
    assignNotice.value = ''
    const signal = activeSignal()
    try {
      const receipt = await assignParticipantCourses(
        { ...options.getCtx(), signal },
        options.getCompany(),
        person.user_id,
        assignSelected.value,
      )
      if (signal.aborted) return
      assignOpen.value = false
      assignSelected.value = []
      assignNotice.value = receipt.enrolled.length
        ? `${receipt.enrolled.length} Kurs(e) zugewiesen.`
        : 'Die Teilnahme war bereits erfasst.'
      options.onUpdated()
      void loadOverview(false)
      void loadHistory(false)
    } catch (error) {
      if (signal.aborted) return
      const kind = classifyParticipantError(error)
      assignError.value =
        kind === 'conflict'
          ? 'Mindestens ein Kurs ist nicht mehr verfügbar. Prüfe die Auswahl.'
          : 'Die Einschreibung konnte nicht bestätigt werden.'
    } finally {
      if (!signal.aborted) assignSaving.value = false
    }
  }

  async function loadExamResults() {
    const person = options.getParticipant()
    if (!person || examsLoading.value) return
    examsLoading.value = true
    examsError.value = false
    const signal = activeSignal()
    try {
      const data = await readPublishedExamResults(
        { ...options.getCtx(), signal, run: '', config: options.getConfig() },
        { participant: person.user_id, organisation: options.getCompany().id },
      )
      if (signal.aborted) return
      examResults.value = data
    } catch {
      if (!signal.aborted) examsError.value = true
    } finally {
      if (!signal.aborted) examsLoading.value = false
    }
  }

  function toggleExams() {
    examsOpen.value = !examsOpen.value
    if (examsOpen.value && !examResults.value && !examsLoading.value) {
      void loadExamResults()
    }
  }

  watch(
    [options.isOpen, () => options.getParticipant()?.user_id],
    ([open, userId], previous) => {
      const [prevOpen, prevUserId] = previous ?? [false, undefined]
      if (!open || !userId) {
        resetAll()
        return
      }
      if (!prevOpen || userId !== prevUserId) {
        resetAll()
        void loadOverview(false)
        void loadHistory(false)
      }
    },
    { immediate: true },
  )

  onScopeDispose(() => detailController?.abort())

  const refAlert = computed(() => {
    if (referenceStale.value)
      return {
        color: 'warning' as const,
        variant: 'subtle' as const,
        role: 'alert',
        description: 'Die Mitgliedschaft wurde geändert. Übernimm den aktuellen Stand vor dem Speichern.',
      }
    if (referenceError.value)
      return {
        color: 'error' as const,
        variant: 'subtle' as const,
        role: 'alert',
        description: referenceError.value,
      }
    if (referenceNotice.value)
      return {
        color: 'success' as const,
        variant: 'subtle' as const,
        role: 'status',
        description: referenceNotice.value,
      }
    return null
  })
  const classAlert = computed(() => {
    if (classStale.value || classError.value)
      return {
        color: 'error' as const,
        variant: 'subtle' as const,
        role: 'alert',
        description: classStale.value
          ? 'Die Mitgliedschaft wurde geändert. Bitte erneut laden.'
          : classError.value,
      }
    if (classNotice.value)
      return {
        color: 'success' as const,
        variant: 'subtle' as const,
        role: 'status',
        description: classNotice.value,
      }
    return null
  })
  const isCourseDisabled = (runId: string) =>
    assignSaving.value ||
    (assignSelected.value.length >= COMPANY_COURSE_ASSIGNMENT_LIMIT && !assignSelected.value.includes(runId))
  const courseHref = (runId: string, exams = false) =>
    `/courses?run=${encodeURIComponent(runId)}&view=course${exams ? '&section=exams' : ''}`

  return {
    busy,
    refAlert,
    classAlert,
    isCourseDisabled,
    courseHref,
    referenceValue,
    referenceSaving,
    referenceStale,
    referenceChanged,
    referenceNotice,
    referenceError,
    referenceDraft,
    classValue,
    classSaving,
    classStale,
    classChanged,
    classNotice,
    classError,
    overviewItems,
    overviewHasMore,
    overviewLoading,
    overviewError,
    historyItems,
    historyHasMore,
    historyLoading,
    historyError,
    assignOpen,
    assignSearch,
    assignCourses,
    assignHasMore,
    assignLoading,
    assignSaving,
    assignSelected,
    assignError,
    assignNotice,
    examsOpen,
    examsLoading,
    examsError,
    examResults,
    setReferenceInput,
    setClassInput,
    saveReference,
    saveClass,
    loadOverview,
    loadHistory,
    loadAssignable,
    openAssign,
    toggleAssignCourse,
    submitAssignment,
    loadExamResults,
    toggleExams,
  }
}
