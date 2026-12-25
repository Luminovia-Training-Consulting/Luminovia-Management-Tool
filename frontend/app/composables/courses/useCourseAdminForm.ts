import { computed, onScopeDispose, ref, shallowRef, watch, type Ref } from 'vue'
import { z } from 'zod'
import { useDirtyGuard } from '~/composables/useDirtyGuard'
import { useInstallation } from '~/composables/useInstallation'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import { useSessionRoles } from '~/composables/useSessionRoles'
import { abortSignalAny, abortSignalTimeout } from '~/lib/abort-signal'
import { instant as toInstant } from '~/lib/agenda-command'
import { companyLimit } from '~/lib/company-directory'
import { courseTitle, type CourseDetail } from '~/lib/course-library'
import { planningFailure, planCompanies, runDraft, type SlotDraft } from '~/lib/course-planning'
import { deletionAccess, type DeletionContext } from '~/lib/entity-removal'
import { readJob, type JobDetail } from '~/lib/jobs'
import { sessionRequest } from '~/lib/order-request'
import { readTopics, type ProfileTopic } from '~/lib/profile'
import { fetchPortalQuery, invalidateDomainQueries } from '~/lib/query-client'
import { safeRandomUuid } from '~/lib/random-uuid'
import {
  BUSY_RETRY_DELAYS_MS,
  RPC_TIMEOUT_MS,
  isAuthTokenError,
  resolveCurrentSession,
  shouldRetryBusyRpc,
  sleepAbortable,
} from '~/lib/scoped-rpc'
import { teachingLanguageCodes } from '../../../shared/jobs/matching'

const uuid = z.uuid()
const contactSchema = z.object({
  id: uuid,
  name: z.string(),
  position: z.string().nullish(),
  email: z.string().nullish(),
  phone: z.string().nullish(),
})
const venueProposalSchema = z.object({
  id: uuid,
  is_default: z.boolean(),
  archived_at: z.iso.datetime({ offset: true }).nullable(),
  details: z.object({
    name: z.string().optional(),
    city: z.string().optional(),
    room: z.string().optional(),
    time_zone: z.string().optional(),
  }),
})
const matchingSchema = z.object({
  version: z.int().positive(),
  can_edit: z.boolean(),
  can_admin_override: z.boolean().optional(),
  qualification_topics: z.array(uuid).max(20),
  document_evidence_required: z.boolean(),
  teaching_languages: z.array(z.string()).max(12),
})
const chatProtectionSchema = z.object({
  global: z.object({ enabled: z.boolean(), version: z.int().nonnegative() }).nullable(),
  company: z.object({ enabled: z.boolean(), version: z.int().nonnegative() }).nullable(),
  global_enforced: z.boolean(),
  can_write: z.boolean(),
})
const archiveLifecycleSchema = z.object({
  version: z.int().nonnegative(),
  can_manage: z.boolean(),
  status: z.string().optional(),
  claims: z.array(z.unknown()).optional(),
  confirmed_count: z.int().nonnegative().optional(),
})

export type CompanyProposal = {
  id: string
  name: string
  timeZone: string | null
  contactName: string | null
  contactEmail: string | null
  contactPhone: string | null
  venueLabel: string | null
}

export type CompanyOption = {
  id: string
  name: string
  time_zone: string | null
}

export type MatchingState = z.infer<typeof matchingSchema>
export type ChatState = z.infer<typeof chatProtectionSchema>

export interface UseCourseAdminFormOptions {
  course: () => CourseDetail
  open: Ref<boolean>
  onSaved: () => void
}

export const COURSE_ADMIN_JOB_STATUS_LABELS: Readonly<Record<string, string>> = {
  draft: 'Entwurf',
  published: 'Veröffentlicht',
  filled: 'Besetzt',
  archived: 'Archiviert',
}

function resolveCourseTopicIds(course: CourseDetail, catalogue: readonly ProfileTopic[]): string[] {
  const matched = new Set<string>()
  for (const item of course.topics ?? []) {
    if (uuid.safeParse(item.id).success) {
      matched.add(item.id)
      continue
    }
    const targetName = item.name.trim().toLowerCase()
    if (!targetName) continue
    const found = catalogue.find(
      (row) =>
        row.label_de?.trim().toLowerCase() === targetName ||
        row.label_en?.trim().toLowerCase() === targetName,
    )
    if (found && uuid.safeParse(found.id).success) matched.add(found.id)
  }
  return [...matched]
}

export function useCourseAdminForm({ course, open, onSaved }: UseCourseAdminFormOptions) {
  const portal = usePortal()
  const { session, permissions } = usePortalAuth()
  const { roles } = useSessionRoles(() => false)
  const { capabilities } = useInstallation()

  const isAdmin = computed(() => roles.value.includes('admin') || roles.value.includes('owner'))
  const canManageJobs = computed(() => permissions.value.includes('jobs.manage'))
  const canManageCommission = computed(
    () =>
      permissions.value.includes('jobs.manage') ||
      permissions.value.includes('finance.gross.read') ||
      permissions.value.includes('courses.manage'),
  )

  const activeTab = ref('details')

  const initialCourse = course()
  const title = ref(courseTitle(initialCourse))
  const description = ref(initialCourse.course_templates?.description ?? '')
  const syllabus = ref(initialCourse.course_templates?.syllabus ?? '')
  const prerequisites = ref(initialCourse.course_templates?.prerequisites ?? '')
  const examRequired = ref(Boolean(initialCourse.course_templates?.exam_required))
  const language = ref(initialCourse.teaching_language ?? '')
  const deliveryType = ref<'online' | 'onsite'>(initialCourse.delivery_type ?? 'online')
  const venue = ref(initialCourse.venue ?? '')
  const timeZone = ref(initialCourse.time_zone || Intl.DateTimeFormat().resolvedOptions().timeZone)
  const companyId = ref(initialCourse.organisation_id ?? '')
  const archived = ref(Boolean(initialCourse.archived_at))
  const slots = ref<SlotDraft[]>(runDraft(initialCourse).slots)
  const topicIds = shallowRef<string[]>(
    (initialCourse.topics ?? []).map((t) => t.id).filter((id) => uuid.safeParse(id).success),
  )

  const topics = shallowRef<ProfileTopic[]>([])
  const companies = shallowRef<CompanyOption[]>([])
  const proposal = shallowRef<CompanyProposal | null>(null)
  const proposalLoading = ref(false)
  const jobDetails = shallowRef<JobDetail[]>([])
  const jobsLoading = ref(false)
  const jobsError = ref('')
  const matching = shallowRef<MatchingState | null>(null)
  const matchingLanguages = ref('')
  const matchingTopics = shallowRef<string[]>([])
  const matchingEvidence = ref(false)
  const chatProtection = shallowRef<ChatState | null>(null)
  const chatSaving = ref(false)

  const canDeleteJob = ref(false)
  const deletionCtx = shallowRef<DeletionContext>()
  const directEditTarget = shallowRef<{ id: string; title: string }>()
  const archiveTarget = shallowRef<{ id: string; title: string }>()
  const deleteTarget = shallowRef<{ id: string; title: string }>()
  const jobActionBusy = ref(false)

  const saving = ref(false)
  const error = ref('')
  const notice = ref('')

  let controller: AbortController | undefined
  let proposalController: AbortController | undefined
  let jobsController: AbortController | undefined
  let saveController: AbortController | undefined
  let chatController: AbortController | undefined
  let deletionController: AbortController | undefined
  let jobActionController: AbortController | undefined
  let lastProposalOrg = ''
  let userTouchedTopics = false
  const deletedJobIds = new Set<string>()

  type TemplateBaseline = {
    title: string
    description: string
    syllabus: string
    prerequisites: string
    examRequired: boolean
    topicIds: readonly string[]
  }
  type RunBaseline = {
    language: string
    deliveryType: 'online' | 'onsite'
    venue: string
    timeZone: string
    companyId: string
    archived: boolean
    slots: readonly { start: string; end: string }[]
  }
  type MatchingBaseline = {
    languages: string
    topics: readonly string[]
    evidence: boolean
  }

  function snapshotTemplate(): TemplateBaseline {
    return {
      title: title.value,
      description: description.value,
      syllabus: syllabus.value,
      prerequisites: prerequisites.value,
      examRequired: examRequired.value,
      topicIds: [...topicIds.value],
    }
  }
  function snapshotRun(): RunBaseline {
    return {
      language: language.value,
      deliveryType: deliveryType.value,
      venue: venue.value,
      timeZone: timeZone.value,
      companyId: companyId.value,
      archived: archived.value,
      slots: slots.value.map((slot) => ({ start: slot.start, end: slot.end })),
    }
  }
  function snapshotMatching(): MatchingBaseline {
    return {
      languages: matchingLanguages.value,
      topics: [...matchingTopics.value],
      evidence: matchingEvidence.value,
    }
  }
  function sameStrings(a: readonly string[], b: readonly string[]) {
    return a.length === b.length && a.every((item, idx) => item === b[idx])
  }

  const templateBaseline = shallowRef<TemplateBaseline>(snapshotTemplate())
  const runBaseline = shallowRef<RunBaseline>(snapshotRun())
  const matchingBaseline = shallowRef<MatchingBaseline | null>(null)

  const isTemplateDirty = computed(() => {
    const base = templateBaseline.value
    return (
      title.value !== base.title ||
      description.value !== base.description ||
      syllabus.value !== base.syllabus ||
      prerequisites.value !== base.prerequisites ||
      examRequired.value !== base.examRequired ||
      !sameStrings(topicIds.value, base.topicIds)
    )
  })
  const isRunDirty = computed(() => {
    const base = runBaseline.value
    if (
      language.value !== base.language ||
      deliveryType.value !== base.deliveryType ||
      venue.value !== base.venue ||
      timeZone.value !== base.timeZone ||
      companyId.value !== base.companyId ||
      archived.value !== base.archived ||
      slots.value.length !== base.slots.length
    ) {
      return true
    }
    return slots.value.some((slot, idx) => {
      const prev = base.slots[idx]
      return !prev || slot.start !== prev.start || slot.end !== prev.end
    })
  })
  const isMatchingDirty = computed(() => {
    const base = matchingBaseline.value
    if (!base) return false
    return (
      matchingLanguages.value !== base.languages ||
      matchingEvidence.value !== base.evidence ||
      !sameStrings(matchingTopics.value, base.topics)
    )
  })
  const isDirty = computed(
    () => open.value && (isTemplateDirty.value || isRunDirty.value || isMatchingDirty.value),
  )
  useDirtyGuard(isDirty)

  const canEditRunOverrides = computed(() => !course().jobs.length)
  const canEditMatching = computed(() =>
    Boolean(matching.value && (matching.value.can_edit || matching.value.can_admin_override)),
  )
  const isMatchingOverride = computed(() =>
    Boolean(matching.value && !matching.value.can_edit && matching.value.can_admin_override),
  )

  const topicPickerItems = computed(() =>
    topics.value
      .filter((topic) => !topicIds.value.includes(topic.id))
      .map((topic) => ({ id: topic.id, title: topic.label_de || topic.label_en })),
  )

  const matchingTopicPickerItems = computed(() =>
    topics.value
      .filter((topic) => !matchingTopics.value.includes(topic.id))
      .map((topic) => ({ id: topic.id, title: topic.label_de || topic.label_en })),
  )

  function abortAllRequests() {
    controller?.abort()
    proposalController?.abort()
    jobsController?.abort()
    saveController?.abort()
    chatController?.abort()
    deletionController?.abort()
    jobActionController?.abort()
  }

  function resetFromCourse(nextCourse: CourseDetail) {
    title.value = courseTitle(nextCourse)
    description.value = nextCourse.course_templates?.description ?? ''
    syllabus.value = nextCourse.course_templates?.syllabus ?? ''
    prerequisites.value = nextCourse.course_templates?.prerequisites ?? ''
    examRequired.value = Boolean(nextCourse.course_templates?.exam_required)
    language.value = nextCourse.teaching_language ?? ''
    deliveryType.value = nextCourse.delivery_type ?? 'online'
    venue.value = nextCourse.venue ?? ''
    timeZone.value = nextCourse.time_zone || Intl.DateTimeFormat().resolvedOptions().timeZone
    companyId.value = nextCourse.organisation_id ?? ''
    archived.value = Boolean(nextCourse.archived_at)
    slots.value = runDraft(nextCourse).slots
    topicIds.value = topics.value.length
      ? resolveCourseTopicIds(nextCourse, topics.value)
      : (nextCourse.topics ?? []).map((t) => t.id).filter((id) => uuid.safeParse(id).success)
    templateBaseline.value = snapshotTemplate()
    runBaseline.value = snapshotRun()
    matchingBaseline.value = null
  }

  function requestClose() {
    if (saving.value || jobActionBusy.value) return
    if (
      isDirty.value &&
      typeof window !== 'undefined' &&
      typeof window.confirm === 'function' &&
      !window.confirm('Es gibt ungespeicherte Änderungen. Möchten Sie das Fenster wirklich schließen?')
    ) {
      return
    }
    open.value = false
  }

  async function loadJobDetails(force = false) {
    jobsController?.abort()
    jobsError.value = ''
    const currentCourse = course()
    const activeJobs = currentCourse.jobs.filter((job) => !deletedJobIds.has(job.id))
    if (!portal || !session.value || !activeJobs.length) {
      jobsLoading.value = false
      jobDetails.value = []
      return
    }
    const active = new AbortController()
    jobsController = active
    const { signal } = active
    const current = session.value
    jobsLoading.value = true
    try {
      const results = await Promise.allSettled(
        activeJobs.map((job) =>
          fetchPortalQuery(
            { userId: current.user.id, key: `course-job-detail:${job.id}`, ttlMs: 30_000, force, signal },
            (sharedSignal) => readJob(portal, current, job.id, sharedSignal),
          ),
        ),
      )
      if (signal.aborted) return
      const loaded = results.flatMap((res) => (res.status === 'fulfilled' ? [res.value] : []))
      jobDetails.value = loaded.filter((job) => !deletedJobIds.has(job.id))
      if (results.some((res) => res.status === 'rejected')) {
        jobsError.value = loaded.length
          ? 'Einige Auftragsdetails konnten nicht geladen werden.'
          : 'Auftragsdetails konnten nicht geladen werden.'
      }
    } finally {
      if (jobsController === active) {
        jobsController = undefined
        jobsLoading.value = false
      }
    }
  }

  async function loadMetadata() {
    controller?.abort()
    if (!portal || !session.value || !open.value) return
    const active = new AbortController()
    controller = active
    const { signal } = active
    const current = session.value
    const currentCourse = course()
    const ctx = { client: portal, session: current, permissions: permissions.value, signal }

    jobsLoading.value = currentCourse.jobs.length > 0
    jobsError.value = ''
    const tasks: PromiseLike<unknown>[] = [
      readTopics(portal, current, signal)
        .then((rows) => {
          if (signal.aborted) return
          topics.value = rows
          if (!userTouchedTopics) {
            topicIds.value = resolveCourseTopicIds(course(), rows)
            templateBaseline.value = { ...templateBaseline.value, topicIds: [...topicIds.value] }
          }
        })
        .catch(() => {
          // Optional taxonomy fallback.
        }),
      fetchPortalQuery(
        { userId: current.user.id, key: 'admin-edit-companies', ttlMs: 45_000, signal },
        async (sharedSignal) => {
          const list: CompanyOption[] = []
          let after: string | undefined
          for (let page = 0; page < 4; page++) {
            const batch = await planCompanies({ ...ctx, signal: sharedSignal }, after)
            for (const item of batch) {
              list.push({ id: item.id, name: item.name, time_zone: item.time_zone ?? null })
            }
            if (batch.length < companyLimit) break
            after = batch.at(-1)?.id
          }
          return list
        },
      )
        .then((list) => {
          if (!signal.aborted) companies.value = list
        })
        .catch(() => {
          // Keep current organisation selectable even if full directory fails.
        }),
      sessionRequest(portal, current, 'course_chat_protection', { p_run_id: currentCourse.id }, signal)
        .then((data) => {
          if (signal.aborted) return
          const parsed = chatProtectionSchema.safeParse(data)
          if (parsed.success) chatProtection.value = parsed.data
        })
        .catch(() => {
          // Optional chat protection panel.
        }),
    ]

    const firstJob = currentCourse.jobs[0]
    if (firstJob) {
      tasks.push(
        sessionRequest(portal, current, 'job_matching_requirements', { p_job_id: firstJob.id }, signal)
          .then((data) => {
            if (signal.aborted) return
            const parsed = matchingSchema.safeParse(data)
            if (!parsed.success) return
            matching.value = parsed.data
            matchingTopics.value = [...parsed.data.qualification_topics]
            matchingLanguages.value = parsed.data.teaching_languages.join(', ')
            matchingEvidence.value = parsed.data.document_evidence_required
            matchingBaseline.value = snapshotMatching()
          })
          .catch(() => {
            // Optional matching panel.
          }),
      )
    }

    if (currentCourse.jobs.length) {
      tasks.push(loadJobDetails())
    }

    await Promise.allSettled(tasks)
  }

  async function saveWithEditor(
    rpcName: 'save_course_template' | 'save_course_run',
    id: string,
    payload: Record<string, unknown>,
    signal: AbortSignal,
  ) {
    if (!portal || !session.value) throw new Error('session_changed')
    signal.throwIfAborted()
    let activeSession = (await resolveCurrentSession(portal, session.value)).session
    signal.throwIfAborted()
    let tokenRetried = false
    let busyAttempt = 0
    const args = { p_id: id, p_payload: payload }
    for (;;) {
      const { error: err, status } = await portal
        .rpc(rpcName, args)
        .setHeader('Authorization', 'Bearer ' + activeSession.access_token)
        .setHeader('X-Luminovia-Editor', 'course-v1')
        .abortSignal(abortSignalAny([signal, abortSignalTimeout(RPC_TIMEOUT_MS)]))
      signal.throwIfAborted()
      if (!err) {
        await resolveCurrentSession(portal, activeSession)
        signal.throwIfAborted()
        return
      }
      if (!tokenRetried && isAuthTokenError(err, status)) {
        const resolved = await resolveCurrentSession(portal, activeSession)
        signal.throwIfAborted()
        if (resolved.rotated) {
          activeSession = resolved.session
          tokenRetried = true
          continue
        }
      }
      const delay = BUSY_RETRY_DELAYS_MS[busyAttempt++]
      if (delay === undefined || !shouldRetryBusyRpc(err, status, args)) throw err
      await sleepAbortable(delay, signal)
      activeSession = (await resolveCurrentSession(portal, activeSession)).session
      signal.throwIfAborted()
    }
  }

  async function loadCompanyProposal(orgId: string) {
    proposalController?.abort()
    proposal.value = null
    if (!portal || !session.value || !orgId || !uuid.safeParse(orgId).success) {
      lastProposalOrg = ''
      return
    }
    lastProposalOrg = orgId
    const active = new AbortController()
    proposalController = active
    const { signal } = active
    const current = session.value
    proposalLoading.value = true
    try {
      const companyMeta = companies.value.find((item) => item.id === orgId)
      const [contactsRes, venuesRes] = await Promise.allSettled([
        sessionRequest(
          portal,
          current,
          'organisation_directory',
          { p_lookup: 'contacts', company: orgId, after: null },
          signal,
        ),
        sessionRequest(portal, current, 'training_venue_directory', { p_organisation_id: orgId }, signal),
      ])
      if (signal.aborted) return
      const contacts =
        contactsRes.status === 'fulfilled'
          ? (z.array(contactSchema).safeParse(contactsRes.value).data ?? [])
          : []
      const venues =
        venuesRes.status === 'fulfilled'
          ? (z.array(venueProposalSchema).safeParse(venuesRes.value).data ?? [])
          : []
      const activeVenues = venues.filter((item) => !item.archived_at)
      const defaultVenue = activeVenues.find((item) => item.is_default) ?? activeVenues[0]
      const primaryContact = contacts[0]
      const venueLabel = defaultVenue
        ? [defaultVenue.details.name, defaultVenue.details.city, defaultVenue.details.room]
            .filter(Boolean)
            .join(' · ')
        : null
      proposal.value = {
        id: orgId,
        name: companyMeta?.name ?? course().organisations?.name ?? 'Unternehmen',
        timeZone: defaultVenue?.details.time_zone || companyMeta?.time_zone || null,
        contactName: primaryContact?.name ?? null,
        contactEmail: primaryContact?.email ?? null,
        contactPhone: primaryContact?.phone ?? null,
        venueLabel: venueLabel || null,
      }
    } finally {
      if (!signal.aborted && proposalController === active) proposalLoading.value = false
    }
  }

  function applyCompanyProposal() {
    if (!proposal.value) return
    if (proposal.value.timeZone) timeZone.value = proposal.value.timeZone
    if (proposal.value.venueLabel && deliveryType.value === 'onsite') venue.value = proposal.value.venueLabel
    notice.value = 'Standardwerte des Unternehmens übernommen. Bitte speichern.'
  }

  function addTopic(id: string) {
    if (topicIds.value.includes(id)) return
    userTouchedTopics = true
    topicIds.value = [...topicIds.value, id]
  }

  function removeTopic(id: string) {
    userTouchedTopics = true
    topicIds.value = topicIds.value.filter((item) => item !== id)
  }

  function addMatchingTopic(id: string) {
    if (matchingTopics.value.includes(id)) return
    matchingTopics.value = [...matchingTopics.value, id]
  }

  function removeMatchingTopic(id: string) {
    matchingTopics.value = matchingTopics.value.filter((item) => item !== id)
  }

  function formatSlotsPayload(items: SlotDraft[]) {
    if (!items.length || items.length > 60) throw new Error('invalid_time')
    const currentCourse = course()
    const parsed = items
      .map(({ start, end, original }) => ({
        starts_at:
          original && runDraft({ ...currentCourse, course_sessions: [original] }).slots[0]?.start === start
            ? original.starts_at
            : toInstant(start),
        ends_at:
          original && runDraft({ ...currentCourse, course_sessions: [original] }).slots[0]?.end === end
            ? original.ends_at
            : toInstant(end),
      }))
      .sort((a, b) => Date.parse(a.starts_at) - Date.parse(b.starts_at))
    let prevEnd = -Infinity
    for (const slot of parsed) {
      const startMs = Date.parse(slot.starts_at)
      const endMs = Date.parse(slot.ends_at)
      if (startMs < prevEnd || startMs >= endMs) throw new Error('invalid_time')
      prevEnd = endMs
    }
    return parsed
  }

  function invalidateEditedCourse(jobId?: string) {
    invalidateDomainQueries(
      `course-detail:${course().id}`,
      'course-list:',
      'course-facets',
      'course-readiness-batch:',
      ...(jobId
        ? [`course-job-detail:${jobId}`, `course-job-fee:${jobId}`, `course-commission:${jobId}`]
        : []),
      'course-own-fees:',
      'agenda',
      'orders:',
      'dashboard',
    )
  }

  async function saveTemplateChanges() {
    const currentCourse = course()
    if (!portal || !session.value || !currentCourse.template_id || saving.value) return
    const cleanTitle = title.value.trim()
    if (!cleanTitle || cleanTitle.length > 200) {
      error.value = 'Bitte einen Titel zwischen 1 und 200 Zeichen eingeben.'
      return
    }
    saveController?.abort()
    const active = new AbortController()
    saveController = active
    saving.value = true
    error.value = ''
    notice.value = ''
    try {
      const validTopicIds = topicIds.value.filter((item) => uuid.safeParse(item).success)
      const payload = {
        title: cleanTitle,
        description: description.value,
        syllabus: syllabus.value,
        prerequisites: prerequisites.value,
        exam_required: examRequired.value,
        topic_ids: validTopicIds,
        archived: Boolean(currentCourse.course_templates?.archived_at),
        ...(isAdmin.value ? { p_admin_override: true } : {}),
      }
      await saveWithEditor('save_course_template', currentCourse.template_id, payload, active.signal)
      if (active.signal.aborted) return
      templateBaseline.value = snapshotTemplate()
      invalidateEditedCourse()
      notice.value = isAdmin.value
        ? 'Titel, Inhalte und Themen gespeichert (Admin-Override).'
        : 'Titel, Inhalte und Themen gespeichert.'
      onSaved()
    } catch (err) {
      if (!active.signal.aborted) error.value = planningFailure(err)
    } finally {
      if (saveController === active) {
        saveController = undefined
        saving.value = false
      }
    }
  }

  async function saveRunChanges() {
    const currentCourse = course()
    if (!portal || !session.value || saving.value) return
    if (!currentCourse.template_id) {
      error.value = 'Ohne verknüpfte Vorlage können Durchführungsdaten hier nicht gespeichert werden.'
      return
    }
    if (!canEditRunOverrides.value) {
      error.value =
        'Dieser Kurs hat verknüpfte Aufträge. Änderungen an Terminen oder Auftraggeber erfolgen über die Auftragsverwaltung.'
      return
    }
    saveController?.abort()
    const active = new AbortController()
    saveController = active
    saving.value = true
    error.value = ''
    notice.value = ''
    try {
      const sessionRows = formatSlotsPayload(slots.value)
      const payload = {
        template_id: currentCourse.template_id,
        organisation_id: companyId.value ? uuid.parse(companyId.value) : null,
        delivery_type: deliveryType.value,
        venue: venue.value.trim(),
        time_zone: timeZone.value.trim() || Intl.DateTimeFormat().resolvedOptions().timeZone,
        teaching_language: language.value,
        published: currentCourse.published,
        archived: archived.value,
        sessions: sessionRows,
        ...(isAdmin.value ? { p_admin_override: true } : {}),
      }
      await saveWithEditor('save_course_run', currentCourse.id, payload, active.signal)
      if (active.signal.aborted) return
      runBaseline.value = snapshotRun()
      invalidateEditedCourse()
      notice.value = isAdmin.value
        ? 'Durchführung gespeichert (Admin-Override).'
        : 'Durchführung gespeichert.'
      onSaved()
    } catch (err) {
      if (!active.signal.aborted) error.value = planningFailure(err)
    } finally {
      if (saveController === active) {
        saveController = undefined
        saving.value = false
      }
    }
  }

  async function saveMatching() {
    const firstJob = course().jobs[0]
    const current = matching.value
    if (!portal || !session.value || !firstJob || !current || !canEditMatching.value || saving.value) return
    saveController?.abort()
    const active = new AbortController()
    saveController = active
    saving.value = true
    error.value = ''
    notice.value = ''
    try {
      const codes = teachingLanguageCodes(matchingLanguages.value)
      if (matchingEvidence.value && !matchingTopics.value.length) {
        error.value = 'Für einen Dokumentennachweis muss mindestens ein Qualifikationsthema gewählt sein.'
        saving.value = false
        return
      }
      const raw = await sessionRequest(
        portal,
        session.value,
        'save_job_matching_requirements',
        {
          p_job_id: firstJob.id,
          p_expected_version: current.version,
          p_payload: {
            qualification_topics: [...matchingTopics.value],
            teaching_languages: codes,
            document_evidence_required: matchingEvidence.value,
          },
          ...(isMatchingOverride.value ? { p_admin_override: true } : {}),
        },
        active.signal,
      )
      if (active.signal.aborted) return
      matching.value = matchingSchema.parse(raw)
      matchingBaseline.value = snapshotMatching()
      invalidateEditedCourse(firstJob.id)
      notice.value = isMatchingOverride.value
        ? 'Qualifikationsanforderungen gespeichert (Admin-Override).'
        : 'Qualifikationsanforderungen gespeichert.'
      onSaved()
    } catch (err) {
      if (!active.signal.aborted) error.value = planningFailure(err)
    } finally {
      if (saveController === active) {
        saveController = undefined
        saving.value = false
      }
    }
  }

  async function toggleChatProtection(enabled: boolean) {
    const current = chatProtection.value
    if (!portal || !session.value || !current?.can_write || chatSaving.value) return
    chatController?.abort()
    const active = new AbortController()
    chatController = active
    chatSaving.value = true
    error.value = ''
    notice.value = ''
    try {
      const raw = await sessionRequest(
        portal,
        session.value,
        'set_course_chat_protection',
        {
          p_run_id: course().id,
          p_global: false,
          p_enabled: enabled,
          p_expected_version: current.company?.version ?? 0,
        },
        active.signal,
      )
      if (active.signal.aborted) return
      chatProtection.value = chatProtectionSchema.parse(raw)
      notice.value = enabled ? 'Kurs-Chat-Schutz aktiviert.' : 'Kurs-Chat-Schutz deaktiviert.'
    } catch {
      if (!active.signal.aborted) error.value = 'Kurs-Chat-Einstellung konnte nicht aktualisiert werden.'
    } finally {
      if (chatController === active) {
        chatController = undefined
        chatSaving.value = false
      }
    }
  }

  function openDeleteJob(job: JobDetail) {
    const currentSession = session.value
    if (!portal || !currentSession || !canDeleteJob.value) return
    error.value = ''
    notice.value = ''
    if (!deletionCtx.value || deletionCtx.value.signal.aborted) {
      deletionController?.abort()
      deletionController = new AbortController()
      deletionCtx.value = { client: portal, session: currentSession, signal: deletionController.signal }
    } else {
      deletionCtx.value = { ...deletionCtx.value, session: currentSession }
    }
    deleteTarget.value = { id: job.id, title: job.title }
  }

  function refreshJob(jobId: string) {
    invalidateEditedCourse(jobId)
    void loadJobDetails(true)
    onSaved()
  }

  function onJobEdited() {
    const jobId = directEditTarget.value?.id
    directEditTarget.value = undefined
    notice.value = 'Auftrag aktualisiert.'
    error.value = ''
    invalidateEditedCourse(jobId)
    void loadJobDetails(true)
    onSaved()
  }

  function onJobDeleted() {
    const target = deleteTarget.value
    const deletedId = target?.id
    deleteTarget.value = undefined
    if (deletedId) {
      deletedJobIds.add(deletedId)
      jobDetails.value = jobDetails.value.filter((job) => job.id !== deletedId)
      if (course().jobs[0]?.id === deletedId) {
        matching.value = null
        matchingBaseline.value = null
      }
    }
    notice.value = target ? `„${target.title}“ wurde endgültig gelöscht.` : 'Auftrag gelöscht.'
    error.value = ''
    invalidateEditedCourse()
    if (course().jobs.some((job) => !deletedJobIds.has(job.id))) {
      void loadJobDetails(true)
    } else {
      jobsLoading.value = false
      jobsError.value = ''
    }
    onSaved()
  }

  async function confirmArchiveJob() {
    const target = archiveTarget.value
    const currentSession = session.value
    if (!target || !portal || !currentSession || jobActionBusy.value) return
    jobActionController?.abort()
    const active = new AbortController()
    jobActionController = active
    jobActionBusy.value = true
    error.value = ''
    notice.value = ''
    try {
      const rawLifecycle = await sessionRequest(
        portal,
        currentSession,
        'job_lifecycle',
        { p_job_id: target.id },
        active.signal,
      )
      const lifecycle = archiveLifecycleSchema.parse(rawLifecycle)
      const hasConfirmed = (lifecycle.confirmed_count ?? 0) > 0 || (lifecycle.claims?.length ?? 0) > 0
      if (!lifecycle.can_manage || lifecycle.status === 'archived' || hasConfirmed) {
        archiveTarget.value = undefined
        error.value = 'Dieser Auftrag kann derzeit nicht archiviert werden.'
        return
      }
      const receipt = await sessionRequest(
        portal,
        currentSession,
        'manage_job_offer',
        {
          p_job_id: target.id,
          p_expected_version: lifecycle.version,
          p_action: 'archived',
          p_payload: {},
          p_request_id: safeRandomUuid(),
        },
        active.signal,
      )
      if (receipt !== target.id) throw new Error('unconfirmed')
      if (active.signal.aborted) return
      archiveTarget.value = undefined
      notice.value = `„${target.title}“ wurde archiviert.`
      invalidateEditedCourse(target.id)
      void loadJobDetails(true)
      onSaved()
    } catch {
      if (!active.signal.aborted) {
        archiveTarget.value = undefined
        error.value = 'Der Auftrag konnte nicht archiviert werden.'
      }
    } finally {
      if (jobActionController === active) {
        jobActionController = undefined
        jobActionBusy.value = false
      }
    }
  }

  watch(
    [open, activeTab, canManageJobs, () => session.value?.user.id],
    ([isOpen, tab, allowed, userId]) => {
      if (!isOpen || tab !== 'jobs' || !allowed || !portal || !userId || !session.value) return
      if (deletionCtx.value && deletionCtx.value.session.user.id === userId) return
      deletionController?.abort()
      const active = new AbortController()
      deletionController = active
      const ctx: DeletionContext = { client: portal, session: session.value, signal: active.signal }
      deletionCtx.value = ctx
      void deletionAccess(ctx)
        .then((access) => {
          if (!active.signal.aborted) canDeleteJob.value = access.kinds.includes('job')
        })
        .catch(() => {
          if (!active.signal.aborted) canDeleteJob.value = false
        })
    },
    { immediate: true },
  )

  watch(
    [open, () => course().id],
    ([isOpen]) => {
      error.value = ''
      notice.value = ''
      userTouchedTopics = false
      deletedJobIds.clear()
      directEditTarget.value = undefined
      archiveTarget.value = undefined
      deleteTarget.value = undefined
      resetFromCourse(course())
      if (isOpen) {
        void loadMetadata()
        if (companyId.value) void loadCompanyProposal(companyId.value)
        else lastProposalOrg = ''
      } else {
        lastProposalOrg = ''
        proposal.value = null
        canDeleteJob.value = false
        deletionCtx.value = undefined
        abortAllRequests()
      }
    },
    { immediate: true },
  )

  watch(companyId, (next) => {
    if (!open.value) return
    if (!next) {
      lastProposalOrg = ''
      proposal.value = null
      proposalController?.abort()
      return
    }
    if (next === lastProposalOrg) return
    void loadCompanyProposal(next)
  })

  onScopeDispose(abortAllRequests)

  return {
    capabilities,
    isAdmin,
    canManageJobs,
    canManageCommission,
    activeTab,
    title,
    description,
    syllabus,
    prerequisites,
    examRequired,
    language,
    deliveryType,
    venue,
    timeZone,
    companyId,
    archived,
    slots,
    topicIds,
    topics,
    companies,
    proposal,
    proposalLoading,
    jobDetails,
    jobsLoading,
    jobsError,
    matching,
    matchingLanguages,
    matchingTopics,
    matchingEvidence,
    chatProtection,
    chatSaving,
    canDeleteJob,
    deletionCtx,
    directEditTarget,
    archiveTarget,
    deleteTarget,
    jobActionBusy,
    saving,
    error,
    notice,
    isDirty,
    canEditRunOverrides,
    canEditMatching,
    isMatchingOverride,
    topicPickerItems,
    matchingTopicPickerItems,
    loadJobDetails,
    applyCompanyProposal,
    addTopic,
    removeTopic,
    addMatchingTopic,
    removeMatchingTopic,
    saveTemplateChanges,
    saveRunChanges,
    saveMatching,
    toggleChatProtection,
    openDeleteJob,
    refreshJob,
    onJobEdited,
    onJobDeleted,
    confirmArchiveJob,
    requestClose,
  }
}
