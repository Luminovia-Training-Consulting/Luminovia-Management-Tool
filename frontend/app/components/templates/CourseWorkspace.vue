<script setup lang="ts">
import { computed, onScopeDispose, shallowRef, watch } from 'vue'
import { useRoute, useRouter } from '#app'
import CourseDelivery from '~/components/templates/CourseDelivery.vue'
import JobPublishDraft from '~/components/templates/JobPublishDraft.vue'
import CourseOrderRow from '~/components/molecules/CourseOrderRow.vue'
import CourseSchedule from '~/components/molecules/CourseSchedule.vue'
import CompanyLecturerDecisionsList from '~/components/organisms/CompanyLecturerDecisionsList.vue'
import CourseOverview from '~/components/organisms/CourseOverview.vue'
import CourseRoom from '~/components/templates/CourseRoom.vue'
import CourseLtiTools from '~/components/templates/CourseLtiTools.vue'
import CourseSeriesRevision from './CourseSeriesRevision.vue'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import { useSessionRoles } from '~/composables/useSessionRoles'
import { hasJobStaffRole } from '../../../shared/auth/internal-capabilities'
import {
  decideCompanyLecturer,
  readCompanyLecturerDecisions,
  readCompanyRejectedLecturers,
  releaseCompanyRejection,
  type CompanyLecturerDecision,
  type CompanyRejectedLecturer,
} from '~/lib/company-lecturer-decisions'
import { blockLecturerForCompany } from '~/lib/company-roster'
import { scopedRpc } from '~/lib/scoped-rpc'
import AsyncState from '~/components/molecules/AsyncState.vue'
import Alert from '~/components/ui/Alert.vue'
import Button from '~/components/ui/Button.vue'
import Tabs, { type TabItem } from '~/components/ui/Tabs.vue'
import type { CourseDetail, PriceView } from '~/lib/course-library'

const props = defineProps<{
  course: CourseDetail
  manageOrders: boolean
  showPrices: boolean
  price?: PriceView
}>()
const emit = defineEmits<{ priceRequest: [id: string]; reload: [] }>()
const route = useRoute()
const portal = usePortal()
const { permissions, session } = usePortalAuth()
const { roles, loaded: rolesLoaded } = useSessionRoles(() => false)
const router = useRouter()
const allowedSections = [
  'dates',
  'jobs',
  'delivery',
  'materials',
  'teaching',
  'assignments',
  'submissions',
  'lti',
] as const
const roomSections = ['materials', 'teaching', 'assignments', 'submissions'] as const

const isCompanyViewer = computed(
  () =>
    Boolean(props.course.organisation_id) &&
    !props.manageOrders &&
    rolesLoaded.value &&
    roles.value.includes('client') &&
    !hasJobStaffRole(roles.value),
)

type JobDecisionState = {
  decisions?: CompanyLecturerDecision[]
  rejected?: CompanyRejectedLecturer[]
  loading: boolean
  busy: boolean
  error: string
  notice: string
}

const decisionStates = shallowRef<Record<string, JobDecisionState>>({})
let decisionController: AbortController | undefined

function resetDecisions() {
  decisionController?.abort()
  decisionController = undefined
  decisionStates.value = {}
}

watch([() => props.course.id, () => session.value?.access_token], resetDecisions)
onScopeDispose(resetDecisions)

function stateFor(jobId: string): JobDecisionState {
  return decisionStates.value[jobId] ?? { loading: false, busy: false, error: '', notice: '' }
}

function patchDecisionState(jobId: string, patch: Partial<JobDecisionState>) {
  decisionStates.value = {
    ...decisionStates.value,
    [jobId]: { ...stateFor(jobId), ...patch },
  }
}

function decisionContext() {
  const current = session.value
  if (!portal || !current) return undefined
  decisionController ??= new AbortController()
  return {
    client: portal,
    session: current,
    signal: decisionController.signal,
    permissions: permissions.value,
  }
}

async function loadDecisions(jobId: string, preserveNotice = false) {
  const ctx = decisionContext()
  if (!ctx) return
  patchDecisionState(jobId, { loading: true, error: '', ...(preserveNotice ? {} : { notice: '' }) })
  try {
    const [decisions, rejected] = await Promise.all([
      readCompanyLecturerDecisions(ctx, jobId),
      readCompanyRejectedLecturers(ctx, jobId),
    ])
    if (ctx.signal.aborted) return
    patchDecisionState(jobId, { decisions, rejected, loading: false })
  } catch {
    if (!ctx.signal.aborted)
      patchDecisionState(jobId, {
        loading: false,
        error: 'Dozentenentscheidungen konnten nicht geladen werden.',
      })
  }
}

async function submitDecision(
  jobId: string,
  claimId: string,
  decision: 'accepted' | 'rejected',
  options?: { block: boolean; lecturerId: string; lecturerName: string },
) {
  const ctx = decisionContext()
  if (!ctx || stateFor(jobId).busy) return
  patchDecisionState(jobId, { busy: true, error: '', notice: '' })
  try {
    await decideCompanyLecturer(ctx, claimId, decision)
    if (ctx.signal.aborted) return
    let blockSuffix = ''
    if (decision === 'rejected' && options?.block && props.course.organisation_id) {
      try {
        const outcome = await blockLecturerForCompany(
          (route, ...args) => scopedRpc(ctx, route, ...args),
          props.course.organisation_id,
          options.lecturerId,
          options.lecturerName,
        )
        if (outcome === 'blocked') blockSuffix = ' Die Lehrkraft wurde auch für weitere Kurse gesperrt.'
        else if (outcome === 'already_blocked')
          blockSuffix = ' Die Lehrkraft war bereits für weitere Kurse gesperrt.'
        else
          blockSuffix =
            ' Hinweis: Die Sperre für weitere Kurse konnte hier nicht gesetzt werden (bitte unter Unternehmen → Dozenten & Sperren prüfen).'
      } catch {
        blockSuffix =
          ' Hinweis: Die Sperre für weitere Kurse konnte hier nicht gesetzt werden (bitte unter Unternehmen → Dozenten & Sperren prüfen).'
      }
    }
    if (ctx.signal.aborted) return
    await loadDecisions(jobId, true)
    if (ctx.signal.aborted) return
    const updated = stateFor(jobId).decisions?.find((item) => item.claim_id === claimId)
    const notice =
      decision === 'accepted'
        ? 'Lehrkraft wurde akzeptiert.'
        : updated?.status === 'review_required'
          ? 'Für diese Zuweisung bestehen bereits Rechnungen. Die Finanzprüfung zur Entfernung wurde ausgelöst.' +
            blockSuffix
          : 'Lehrkraft wurde entfernt.' + blockSuffix
    patchDecisionState(jobId, { busy: false, notice })
    emit('reload')
  } catch {
    if (!ctx.signal.aborted)
      patchDecisionState(jobId, {
        busy: false,
        error: 'Entscheidung konnte nicht gespeichert werden. Bitte aktuellen Stand prüfen.',
      })
  }
}

async function undoRejection(jobId: string, claimId: string) {
  const ctx = decisionContext()
  if (!ctx || stateFor(jobId).busy) return
  patchDecisionState(jobId, { busy: true, error: '', notice: '' })
  try {
    await releaseCompanyRejection(ctx, claimId)
    if (ctx.signal.aborted) return
    patchDecisionState(jobId, { busy: false, notice: 'Ablehnung wurde aufgehoben.' })
    await loadDecisions(jobId, true)
    emit('reload')
  } catch {
    if (!ctx.signal.aborted)
      patchDecisionState(jobId, {
        busy: false,
        error: 'Ablehnung konnte nicht aufgehoben werden. Bitte aktuellen Stand prüfen.',
      })
  }
}

const section = computed({
  get: () => {
    if (
      typeof route.query.section === 'string' &&
      (allowedSections as readonly string[]).includes(route.query.section)
    )
      return route.query.section
    if (typeof route.query.assignment === 'string' && route.query.assignment) return 'assignments'
    return 'overview'
  },
  set(value: string) {
    void router.replace({ query: { ...route.query, section: value === 'overview' ? undefined : value } })
  },
})

const tabs = computed<TabItem[]>(() => [
  { value: 'overview', label: 'Übersicht' },
  { value: 'dates', label: 'Termine (' + props.course.course_sessions.length + ')' },
  { value: 'jobs', label: 'Aufträge (' + props.course.jobs.length + ')' },
  { value: 'materials', label: 'Materialien' },
  { value: 'delivery', label: 'Ort & Zugang' },
  { value: 'teaching', label: 'Unterricht' },
  { value: 'assignments', label: 'Aufgaben' },
  { value: 'submissions', label: 'Abgaben' },
  { value: 'lti', label: 'Externe Tools' },
])
</script>
<template>
  <Tabs
    v-model="section"
    :items="tabs"
    label="Kursbereich"
    activation-mode="manual"
    class="min-w-0 gap-4 text-sm"
    list-class="grid w-full grid-cols-2 gap-1.5 rounded-2xl p-1.5 sm:grid-cols-3 lg:grid-cols-5"
    trigger-class="min-h-10 px-2.5 text-xs"
  >
    <template #overview>
      <CourseOverview :course="course" />
      <Button v-if="!course.archived_at" variant="accent" shape="pill" class="mt-3" as-child
        ><NuxtLink :to="'/readiness/' + course.id">Kursvorbereitung öffnen</NuxtLink></Button
      >
    </template>
    <template #delivery>
      <CourseDelivery v-if="section === 'delivery'" :course="course" @reload="$emit('reload')" />
    </template>
    <template #dates>
      <CourseSchedule
        :run="course.id"
        :sessions="course.course_sessions"
        :zone="course.time_zone"
        :visible="course.published && !course.archived_at"
      />
      <CourseSeriesRevision
        v-if="!course.archived_at && permissions.includes('courses.manage')"
        :run="course.id"
        @changed="$emit('reload')"
      />
    </template>
    <template #jobs>
      <ul v-if="course.jobs.length" class="space-y-2">
        <CourseOrderRow
          v-for="job in course.jobs"
          :key="job.id"
          :order="job"
          :actor="session?.user.id"
          :show-prices="showPrices"
          :price="price?.job === job.id ? price : undefined"
          @price-request="$emit('priceRequest', $event)"
        >
          <JobPublishDraft
            v-if="
              manageOrders && !course.archived_at && (job.status === 'draft' || job.status === 'published')
            "
            :job-id="job.id"
            :published="job.status === 'published'"
            @changed="$emit('reload')"
          />
          <CompanyLecturerDecisionsList
            v-if="isCompanyViewer"
            :decisions="stateFor(job.id).decisions"
            :rejected="stateFor(job.id).rejected"
            :loading="stateFor(job.id).loading"
            :busy="stateFor(job.id).busy"
            :error="stateFor(job.id).error"
            :notice="stateFor(job.id).notice"
            :can-block="Boolean(course.organisation_id)"
            @load="loadDecisions(job.id)"
            @decide="(claimId, decision, options) => submitDecision(job.id, claimId, decision, options)"
            @release="(claimId) => undoRejection(job.id, claimId)"
          />
        </CourseOrderRow>
      </ul>
      <AsyncState v-else state="empty" message="Keine sichtbaren Aufträge für diese Durchführung." />
    </template>
    <template v-for="area in roomSections" :key="area" #[area]>
      <Alert v-if="course.archived_at" tone="info">
        Für archivierte Kurse ist dieser Bereich geschlossen.
      </Alert>
      <CourseRoom
        v-else-if="section === area"
        :teaching="area === 'teaching'"
        :section="area"
        :zone="course.time_zone"
        :run="course.id"
        :company="Boolean(course.organisation_id) || (!manageOrders && !isCompanyViewer)"
      />
    </template>
    <template #lti>
      <CourseLtiTools v-if="section === 'lti'" :run="course.id" :read-only="Boolean(course.archived_at)" />
    </template>
  </Tabs>
</template>
