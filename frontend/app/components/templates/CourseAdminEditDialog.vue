<script setup lang="ts">
import { computed, defineAsyncComponent, onScopeDispose, ref, shallowRef, watch } from 'vue'
import { z } from 'zod'
import { useInstallation } from '~/composables/useInstallation'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import { useSessionRoles } from '~/composables/useSessionRoles'
import { companyLimit } from '~/lib/company-directory'
import { courseTitle, type CourseDetail } from '~/lib/course-library'
import { planningFailure, planCompanies, runDraft, type SlotDraft } from '~/lib/course-planning'
import { readJob, type JobDetail } from '~/lib/jobs'
import { sessionRequest } from '~/lib/order-request'
import { readTopics, type ProfileTopic } from '~/lib/profile'
import { readTemplates } from '~/lib/template-library'
import { cachedRead, invalidateQueryCache } from '~/lib/query-cache'
import { teachingLanguageCodes } from '../../../shared/jobs/matching'
import { instant as toInstant } from '~/lib/agenda-command'
import FieldLabel from '~/components/atoms/FieldLabel.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import CourseSessionFields from '~/components/molecules/CourseSessionFields.vue'
import Alert from '~/components/ui/Alert.vue'
import Badge from '~/components/ui/Badge.vue'
import Button from '~/components/ui/Button.vue'
import Card from '~/components/ui/Card.vue'
import Checkbox from '~/components/ui/Checkbox.vue'
import Dialog from '~/components/ui/Dialog.vue'
import Input from '~/components/ui/Input.vue'
import Select from '~/components/ui/Select.vue'
import Tabs, { type TabItem } from '~/components/ui/Tabs.vue'
import Textarea from '~/components/ui/Textarea.vue'

const CourseDelivery = defineAsyncComponent(() => import('~/components/templates/CourseDelivery.vue'))
const JobStaffing = defineAsyncComponent(() => import('~/components/templates/JobStaffing.vue'))
const JobCommission = defineAsyncComponent(() => import('~/components/templates/JobCommission.vue'))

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

type CompanyProposal = {
  id: string
  name: string
  timeZone: string | null
  contactName: string | null
  contactEmail: string | null
  contactPhone: string | null
  venueLabel: string | null
}
type CompanyOption = { id: string; name: string; time_zone: string | null }
type MatchingState = z.infer<typeof matchingSchema>
type ChatState = z.infer<typeof chatProtectionSchema>

const props = defineProps<{ course: CourseDetail }>()
const open = defineModel<boolean>('open', { required: true })
const emit = defineEmits<{ saved: []; editLinkedSchedule: [run: CourseDetail] }>()

const portal = usePortal()
const { session, permissions } = usePortalAuth()
const { roles } = useSessionRoles(() => false)
const { capabilities } = useInstallation()
const isAdmin = computed(() => roles.value.includes('admin') || roles.value.includes('owner'))
const canManageCommission = computed(
  () =>
    permissions.value.includes('jobs.manage') ||
    permissions.value.includes('finance.gross.read') ||
    permissions.value.includes('courses.manage'),
)

const activeTab = ref('details')
const tabs: TabItem[] = [
  { value: 'details', label: 'Titel & Inhalte' },
  { value: 'company', label: 'Auftraggeber & Chat' },
  { value: 'delivery', label: 'Ort & Zugang' },
  { value: 'schedule', label: 'Termine' },
  { value: 'jobs', label: 'Honorar & Dozent' },
]

// --- Stammdaten & Inhalte ---
const title = ref(courseTitle(props.course))
const description = ref(props.course.course_templates?.description ?? '')
const syllabus = ref(props.course.course_templates?.syllabus ?? '')
const prerequisites = ref(props.course.course_templates?.prerequisites ?? '')
const examRequired = ref(Boolean(props.course.course_templates?.exam_required))
const language = ref(props.course.teaching_language ?? '')
const deliveryType = ref<'online' | 'onsite'>(props.course.delivery_type ?? 'online')
const venue = ref(props.course.venue ?? '')
const timeZone = ref(props.course.time_zone || Intl.DateTimeFormat().resolvedOptions().timeZone)
const companyId = ref(props.course.organisation_id ?? '')
const archived = ref(Boolean(props.course.archived_at))
const templateArchived = ref<boolean | undefined>(undefined)
const slots = ref<SlotDraft[]>(runDraft(props.course).slots)
const topicIds = shallowRef<string[]>((props.course.topics ?? []).map((t) => t.id))

// --- Loaded metadata ---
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

const saving = ref(false)
const error = ref('')
const notice = ref('')
let controller: AbortController | undefined
let proposalController: AbortController | undefined
let jobsController: AbortController | undefined
let saveController: AbortController | undefined
let chatController: AbortController | undefined

const canEditRunOverrides = computed(() => !props.course.jobs.length)
const canEditMatching = computed(() =>
  Boolean(matching.value && (matching.value.can_edit || matching.value.can_admin_override)),
)
const isMatchingOverride = computed(() =>
  Boolean(matching.value && !matching.value.can_edit && matching.value.can_admin_override),
)

function resetFromCourse(course: CourseDetail) {
  title.value = courseTitle(course)
  description.value = course.course_templates?.description ?? ''
  syllabus.value = course.course_templates?.syllabus ?? ''
  prerequisites.value = course.course_templates?.prerequisites ?? ''
  examRequired.value = Boolean(course.course_templates?.exam_required)
  language.value = course.teaching_language ?? ''
  deliveryType.value = course.delivery_type ?? 'online'
  venue.value = course.venue ?? ''
  timeZone.value = course.time_zone || Intl.DateTimeFormat().resolvedOptions().timeZone
  companyId.value = course.organisation_id ?? ''
  archived.value = Boolean(course.archived_at)
  templateArchived.value = undefined
  slots.value = runDraft(course).slots
  topicIds.value = (course.topics ?? []).map((t) => t.id)
}

async function resolveTemplateArchived(signal: AbortSignal): Promise<boolean> {
  if (templateArchived.value !== undefined) return templateArchived.value
  const targetId = props.course.template_id
  const current = session.value
  if (!portal || !current || !targetId) return false
  let after: string | undefined
  for (let page = 0; page < 10; page++) {
    const batch = await readTemplates({ client: portal, session: current, signal }, after)
    const match = batch.find((row) => row.id === targetId)
    if (match) {
      templateArchived.value = Boolean(match.archived_at)
      return templateArchived.value
    }
    if (batch.length < 50) break
    after = batch.at(-1)?.id
  }
  return false
}

async function loadJobDetails() {
  jobsController?.abort()
  jobsError.value = ''
  if (!portal || !session.value || !props.course.jobs.length) {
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
      props.course.jobs.map((job) => readJob(portal, current, job.id, signal)),
    )
    if (signal.aborted) return
    const loaded = results.flatMap((res) => (res.status === 'fulfilled' ? [res.value] : []))
    jobDetails.value = loaded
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
  const ctx = { client: portal, session: current, permissions: permissions.value, signal }

  jobsLoading.value = props.course.jobs.length > 0
  jobsError.value = ''
  const tasks: PromiseLike<unknown>[] = [
    readTopics(portal, current, signal)
      .then((rows) => {
        if (!signal.aborted) topics.value = rows
      })
      .catch(() => {
        // Optional taxonomy fallback.
      }),
    cachedRead(
      { userId: current.user.id, key: 'admin-edit-companies', ttlMs: 45_000, signal },
      async (sharedSignal) => {
        const list: CompanyOption[] = []
        let after: string | undefined
        for (let page = 0; page < 4; page++) {
          const batch = await planCompanies({ ...ctx, signal: sharedSignal }, after)
          for (const item of batch)
            list.push({ id: item.id, name: item.name, time_zone: item.time_zone ?? null })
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
    portal
      .rpc('course_chat_protection', { p_run_id: props.course.id })
      .abortSignal(signal)
      .then(({ data, error: err }) => {
        if (signal.aborted || err) return
        const parsed = chatProtectionSchema.safeParse(data)
        if (parsed.success) chatProtection.value = parsed.data
      }),
  ]

  const firstJob = props.course.jobs[0]
  if (firstJob) {
    tasks.push(
      portal
        .rpc('job_matching_requirements', { p_job_id: firstJob.id })
        .abortSignal(signal)
        .then(({ data, error: err }) => {
          if (signal.aborted || err) return
          const parsed = matchingSchema.safeParse(data)
          if (!parsed.success) return
          matching.value = parsed.data
          matchingTopics.value = [...parsed.data.qualification_topics]
          matchingLanguages.value = parsed.data.teaching_languages.join(', ')
          matchingEvidence.value = parsed.data.document_evidence_required
        }),
    )
  }

  if (props.course.template_id) {
    tasks.push(
      resolveTemplateArchived(signal).catch(() => {
        // Fallback resolved before saving template changes.
      }),
    )
  }

  if (props.course.jobs.length) {
    tasks.push(loadJobDetails())
  }

  await Promise.allSettled(tasks)
}

async function loadCompanyProposal(orgId: string) {
  proposalController?.abort()
  proposal.value = null
  if (!portal || !session.value || !orgId || !uuid.safeParse(orgId).success) return
  const active = new AbortController()
  proposalController = active
  const { signal } = active
  proposalLoading.value = true
  try {
    const companyMeta = companies.value.find((item) => item.id === orgId)
    const [contactsRes, venuesRes] = await Promise.allSettled([
      portal
        .rpc('organisation_directory', { p_lookup: 'contacts', company: orgId, after: null })
        .abortSignal(signal),
      portal.rpc('training_venue_directory', { p_organisation_id: orgId }).abortSignal(signal),
    ])
    if (signal.aborted) return
    const contacts =
      contactsRes.status === 'fulfilled' && !contactsRes.value.error
        ? (z.array(contactSchema).safeParse(contactsRes.value.data).data ?? [])
        : []
    const venues =
      venuesRes.status === 'fulfilled' && !venuesRes.value.error
        ? (z.array(venueProposalSchema).safeParse(venuesRes.value.data).data ?? [])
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
      name: companyMeta?.name ?? props.course.organisations?.name ?? 'Unternehmen',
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

function toggleTopic(id: string) {
  topicIds.value = topicIds.value.includes(id)
    ? topicIds.value.filter((item) => item !== id)
    : [...topicIds.value, id]
}

function toggleMatchingTopic(id: string) {
  matchingTopics.value = matchingTopics.value.includes(id)
    ? matchingTopics.value.filter((item) => item !== id)
    : [...matchingTopics.value, id]
}

function formatSlotsPayload(items: SlotDraft[]) {
  if (!items.length || items.length > 60) throw new Error('invalid_time')
  const parsed = items
    .map(({ start, end, original }) => ({
      starts_at:
        original && runDraft({ ...props.course, course_sessions: [original] }).slots[0]?.start === start
          ? original.starts_at
          : toInstant(start),
      ends_at:
        original && runDraft({ ...props.course, course_sessions: [original] }).slots[0]?.end === end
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

async function saveTemplateChanges() {
  if (!portal || !session.value || !props.course.template_id || saving.value) return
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
    const isTemplateArchived = await resolveTemplateArchived(active.signal)
    if (active.signal.aborted) return
    const payload = {
      title: cleanTitle,
      description: description.value,
      syllabus: syllabus.value,
      prerequisites: prerequisites.value,
      exam_required: examRequired.value,
      topic_ids: [...topicIds.value],
      archived: isTemplateArchived,
      ...(isAdmin.value ? { p_admin_override: true } : {}),
    }
    const { error: err } = await portal
      .rpc('save_course_template', { p_id: props.course.template_id, p_payload: payload })
      .setHeader('Authorization', 'Bearer ' + session.value.access_token)
      .setHeader('X-Luminovia-Editor', 'course-v1')
      .abortSignal(active.signal)
    if (active.signal.aborted) return
    if (err) throw err
    invalidateQueryCache('course-')
    invalidateQueryCache('agenda')
    notice.value = isAdmin.value
      ? 'Titel, Inhalte und Themen gespeichert (Admin-Override).'
      : 'Titel, Inhalte und Themen gespeichert.'
    emit('saved')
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
  if (!portal || !session.value || saving.value) return
  if (!props.course.template_id) {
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
      template_id: props.course.template_id,
      organisation_id: companyId.value ? uuid.parse(companyId.value) : null,
      delivery_type: deliveryType.value,
      venue: venue.value.trim(),
      time_zone: timeZone.value.trim() || Intl.DateTimeFormat().resolvedOptions().timeZone,
      teaching_language: language.value,
      published: props.course.published,
      archived: archived.value,
      sessions: sessionRows,
      ...(isAdmin.value ? { p_admin_override: true } : {}),
    }
    const { error: err } = await portal
      .rpc('save_course_run', { p_id: props.course.id, p_payload: payload })
      .setHeader('Authorization', 'Bearer ' + session.value.access_token)
      .setHeader('X-Luminovia-Editor', 'course-v1')
      .abortSignal(active.signal)
    if (active.signal.aborted) return
    if (err) throw err
    invalidateQueryCache('course-')
    invalidateQueryCache('agenda')
    notice.value = isAdmin.value ? 'Durchführung gespeichert (Admin-Override).' : 'Durchführung gespeichert.'
    emit('saved')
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
  const firstJob = props.course.jobs[0]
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
    invalidateQueryCache('course-')
    notice.value = isMatchingOverride.value
      ? 'Qualifikationsanforderungen gespeichert (Admin-Override).'
      : 'Qualifikationsanforderungen gespeichert.'
    emit('saved')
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
        p_run_id: props.course.id,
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

watch(
  [open, () => props.course.id],
  ([isOpen]) => {
    error.value = ''
    notice.value = ''
    resetFromCourse(props.course)
    if (isOpen) {
      void loadMetadata()
      if (companyId.value) void loadCompanyProposal(companyId.value)
    } else {
      controller?.abort()
      proposalController?.abort()
      jobsController?.abort()
      saveController?.abort()
      chatController?.abort()
    }
  },
  { immediate: true },
)

watch(companyId, (next) => {
  if (open.value && next) void loadCompanyProposal(next)
  else proposal.value = null
})

onScopeDispose(() => {
  controller?.abort()
  proposalController?.abort()
  jobsController?.abort()
  saveController?.abort()
  chatController?.abort()
})
</script>

<template>
  <Dialog
    v-model:open="open"
    class="max-h-[92dvh] w-[min(64rem,calc(100%-2rem))]"
    title="Kurs & Auftrag bearbeiten"
    :description="courseTitle(course)"
  >
    <div class="grid min-w-0 gap-4 text-sm">
      <div v-if="isAdmin" class="flex flex-wrap items-center gap-2">
        <Badge variant="warning">Admin-Override aktiv</Badge>
        <span class="text-xs text-muted-foreground">
          Änderungen an Live-Vorlagen, Durchführung und Qualifikationen werden revisionssicher protokolliert.
        </span>
      </div>
      <Alert v-if="notice" tone="success" role="status">{{ notice }}</Alert>
      <Alert v-if="error" tone="destructive" role="alert">{{ error }}</Alert>
      <Tabs
        v-model="activeTab"
        :items="tabs"
        label="Bearbeitungsbereiche"
        activation-mode="manual"
        class="min-w-0 gap-4"
        list-class="grid w-full grid-cols-2 gap-1.5 rounded-2xl p-1.5 sm:grid-cols-5"
        trigger-class="min-h-9 px-2 text-xs"
      >
        <template #details>
          <div class="grid gap-4">
            <Alert v-if="!course.template_id" tone="info">
              Dieser Kurs ist keiner Vorlage zugeordnet. Titel und Beschreibung können nur mit Vorlage
              geändert werden.
            </Alert>
            <template v-else>
              <FieldLabel label="Kurstitel">
                <Input v-model="title" maxlength="200" :disabled="saving" />
              </FieldLabel>
              <FieldLabel label="Beschreibung">
                <Textarea v-model="description" rows="4" maxlength="12000" :disabled="saving" />
              </FieldLabel>
              <FieldLabel label="Kursinhalte / Syllabus">
                <Textarea v-model="syllabus" rows="4" maxlength="30000" :disabled="saving" />
              </FieldLabel>
              <FieldLabel label="Voraussetzungen">
                <Textarea v-model="prerequisites" rows="3" maxlength="8000" :disabled="saving" />
              </FieldLabel>
              <div class="flex flex-wrap items-center gap-4">
                <Checkbox v-model="examRequired" :disabled="saving">Prüfung erforderlich</Checkbox>
              </div>
              <div v-if="topics.length" class="grid gap-2 rounded-xl border border-hairline/80 p-3">
                <p class="text-xs font-semibold text-muted-foreground">Vorlagenthemen</p>
                <div class="flex flex-wrap gap-2">
                  <Button
                    v-for="topic in topics"
                    :key="topic.id"
                    type="button"
                    size="sm"
                    shape="pill"
                    :variant="topicIds.includes(topic.id) ? 'brand' : 'outline'"
                    :aria-pressed="topicIds.includes(topic.id)"
                    :disabled="saving"
                    @click="toggleTopic(topic.id)"
                  >
                    {{ topic.label_de || topic.label_en }}
                  </Button>
                </div>
              </div>
              <div class="flex justify-end">
                <Button :disabled="saving || !title.trim()" @click="saveTemplateChanges">
                  {{ saving ? 'Wird gespeichert …' : 'Titel, Inhalte & Themen speichern' }}
                </Button>
              </div>
            </template>

            <Card v-if="course.jobs.length && matching" accent="lilac" class="grid gap-3 rounded-2xl p-4">
              <div class="flex flex-wrap items-center justify-between gap-2">
                <h3 class="font-display text-sm font-bold tracking-tight">
                  Qualifikationsanforderungen (Auftrag)
                </h3>
                <Badge v-if="isMatchingOverride" variant="warning">Admin-Override aktiv</Badge>
              </div>
              <FieldLabel label="Unterrichtssprachen (ISO-Codes, kommagetrennt, z. B. de, en)">
                <Input v-model="matchingLanguages" :disabled="saving || !canEditMatching" />
              </FieldLabel>
              <Checkbox v-model="matchingEvidence" :disabled="saving || !canEditMatching">
                Dokumentennachweis erforderlich
              </Checkbox>
              <div v-if="topics.length" class="flex flex-wrap gap-2">
                <Button
                  v-for="topic in topics"
                  :key="'match-' + topic.id"
                  type="button"
                  size="sm"
                  shape="pill"
                  :variant="matchingTopics.includes(topic.id) ? 'brand' : 'outline'"
                  :aria-pressed="matchingTopics.includes(topic.id)"
                  :disabled="saving || !canEditMatching"
                  @click="toggleMatchingTopic(topic.id)"
                >
                  {{ topic.label_de || topic.label_en }}
                </Button>
              </div>
              <Alert v-if="!canEditMatching" tone="info">
                Die Anforderungen dieses Auftrags sind im aktuellen Status gesperrt.
              </Alert>
              <div v-else class="flex justify-end">
                <Button variant="outline" :disabled="saving" @click="saveMatching">
                  Qualifikationen speichern
                </Button>
              </div>
            </Card>
          </div>
        </template>

        <template #company>
          <div class="grid gap-4">
            <Alert v-if="!canEditRunOverrides" tone="warning">
              Dieser Kurs hat verknüpfte Aufträge. Ein Wechsel des Auftraggebers ist gesperrt, um bestehende
              Abrechnungen und Zugriffsrechte zu schützen.
            </Alert>
            <FieldLabel label="Auftraggeber / Unternehmen">
              <Select v-model="companyId" :disabled="saving || !canEditRunOverrides">
                <option value="">Kein Unternehmen (offener Kurs)</option>
                <option v-if="companyId && !companies.some((c) => c.id === companyId)" :value="companyId">
                  {{ course.organisations?.name || companyId }}
                </option>
                <option v-for="company in companies" :key="company.id" :value="company.id">
                  {{ company.name }}
                </option>
              </Select>
            </FieldLabel>
            <Card v-if="proposalLoading" class="p-4 text-xs text-muted-foreground">
              Standardwerte des Unternehmens werden geladen …
            </Card>
            <Card v-else-if="proposal" accent="mint" class="grid gap-2 rounded-2xl p-4">
              <div class="flex flex-wrap items-center justify-between gap-2">
                <p class="font-semibold">Vorschlag aus Unternehmensprofil: {{ proposal.name }}</p>
                <Button
                  type="button"
                  size="sm"
                  variant="tinted"
                  shape="pill"
                  :disabled="saving || !canEditRunOverrides"
                  @click="applyCompanyProposal"
                >
                  Standardwerte übernehmen
                </Button>
              </div>
              <dl class="grid gap-1.5 text-xs text-muted-foreground sm:grid-cols-2">
                <div>
                  <dt class="font-medium text-foreground">Standard-Ansprechperson</dt>
                  <dd>
                    {{
                      proposal.contactName
                        ? [proposal.contactName, proposal.contactEmail, proposal.contactPhone]
                            .filter(Boolean)
                            .join(' · ')
                        : 'Nicht hinterlegt'
                    }}
                  </dd>
                </div>
                <div>
                  <dt class="font-medium text-foreground">Zeitzone</dt>
                  <dd>{{ proposal.timeZone || 'Nicht hinterlegt' }}</dd>
                </div>
                <div class="sm:col-span-2">
                  <dt class="font-medium text-foreground">Standard-Veranstaltungsort</dt>
                  <dd>{{ proposal.venueLabel || 'Kein Standardort hinterlegt' }}</dd>
                </div>
              </dl>
            </Card>
            <div class="grid gap-3 sm:grid-cols-3">
              <FieldLabel label="Durchführungstyp">
                <Select v-model="deliveryType" :disabled="saving || !canEditRunOverrides">
                  <option value="online">Online</option>
                  <option value="onsite">Vor Ort</option>
                </Select>
              </FieldLabel>
              <FieldLabel label="Sprache">
                <Select v-model="language" :disabled="saving || !canEditRunOverrides">
                  <option value="">Nicht festgelegt</option>
                  <option value="de">Deutsch</option>
                  <option value="en">Englisch</option>
                </Select>
              </FieldLabel>
              <FieldLabel label="Zeitzone">
                <Input v-model="timeZone" :disabled="saving || !canEditRunOverrides" />
              </FieldLabel>
            </div>
            <FieldLabel label="Veranstaltungsort (Kurzangabe)">
              <Input v-model="venue" maxlength="500" :disabled="saving || !canEditRunOverrides" />
            </FieldLabel>
            <Checkbox v-model="archived" :disabled="saving || !canEditRunOverrides">
              Durchführung archiviert
            </Checkbox>
            <div v-if="canEditRunOverrides" class="flex justify-end">
              <Button :disabled="saving" @click="saveRunChanges">
                Durchführung &amp; Auftraggeber speichern
              </Button>
            </div>

            <Card v-if="chatProtection" accent="blue" class="grid gap-2.5 rounded-2xl p-4">
              <div class="flex flex-wrap items-center justify-between gap-2">
                <div>
                  <h3 class="font-display text-sm font-bold tracking-tight">Kurs-Chat-Schutz</h3>
                  <p class="text-xs text-muted-foreground">
                    Steuert, ob Kontaktdaten-Schutz im Kurs-Chat für diesen Kurs aktiv ist.
                  </p>
                </div>
                <Badge
                  :variant="
                    chatProtection.company?.enabled || chatProtection.global_enforced
                      ? 'success'
                      : 'secondary'
                  "
                >
                  {{
                    chatProtection.global_enforced
                      ? 'Global erzwungen'
                      : chatProtection.company?.enabled
                        ? 'Aktiv'
                        : 'Aus'
                  }}
                </Badge>
              </div>
              <Checkbox
                :model-value="Boolean(chatProtection.company?.enabled)"
                :disabled="chatSaving || !chatProtection.can_write || chatProtection.global_enforced"
                @update:model-value="toggleChatProtection"
              >
                Schutz für diesen Kurs aktivieren
              </Checkbox>
            </Card>
          </div>
        </template>

        <template #delivery>
          <CourseDelivery v-if="activeTab === 'delivery'" :course="course" @reload="emit('saved')" />
        </template>

        <template #schedule>
          <div class="grid gap-4">
            <template v-if="!canEditRunOverrides">
              <Alert tone="warning">
                Verknüpfte Termine werden über die Auftragsprüfung synchronisiert, damit Buchungen und Fristen
                konsistent bleiben.
              </Alert>
              <Button
                v-if="course.jobs.length === 1 && !course.archived_at"
                variant="outline"
                class="justify-self-start"
                @click="emit('editLinkedSchedule', course)"
              >
                Verknüpfte Kurstermine prüfen &amp; ändern
              </Button>
            </template>
            <template v-else>
              <CourseSessionFields v-model="slots" :disabled="saving" />
              <div class="flex justify-end">
                <Button :disabled="saving" @click="saveRunChanges">Termine speichern</Button>
              </div>
            </template>
          </div>
        </template>

        <template #jobs>
          <AsyncState v-if="jobsLoading" state="loading" />
          <Alert v-else-if="!course.jobs.length" tone="info">
            Diesem Kurs ist noch kein Auftrag zugeordnet.
          </Alert>
          <div v-else class="grid gap-4">
            <Alert v-if="jobsError" tone="destructive" role="alert">
              <div class="flex flex-wrap items-center justify-between gap-2">
                <span>{{ jobsError }}</span>
                <Button variant="outline" size="sm" @click="loadJobDetails">Erneut versuchen</Button>
              </div>
            </Alert>
            <Alert tone="info">
              Honorar- und Preisänderungen nach erfolgter Rechnungsstellung unterliegen den Finanz- und
              Revisionssperren des Backends.
            </Alert>
            <Card v-for="job in jobDetails" :key="job.id" accent="peach" class="grid gap-3 rounded-2xl p-4">
              <div class="flex flex-wrap items-center justify-between gap-2">
                <h3 class="font-display text-sm font-bold tracking-tight">{{ job.title }}</h3>
                <Badge variant="secondary">{{ job.status }}</Badge>
              </div>
              <JobStaffing :job="job" @changed="emit('saved')" />
              <JobCommission
                v-if="!job.company_internal && !job.dispatch_only && canManageCommission && capabilities"
                :job="job"
                :internal="capabilities.edition === 'internal'"
                @saved="emit('saved')"
              />
            </Card>
          </div>
        </template>
      </Tabs>
    </div>
  </Dialog>
</template>
