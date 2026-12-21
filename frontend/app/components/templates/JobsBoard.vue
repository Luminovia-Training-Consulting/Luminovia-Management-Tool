<script setup lang="ts">
import TrainingCompensation from '~/components/templates/TrainingCompensation.vue'
import JobCommission from '~/components/templates/JobCommission.vue'
import { RouterLink } from 'vue-router'
import JobRequirements from '~/components/templates/JobRequirements.vue'
import JobStaffing from '~/components/templates/JobStaffing.vue'
import JobLinks from '~/components/templates/JobLinks.vue'
import JobViews from '~/components/templates/JobViews.vue'
import JobSickDay from '~/components/templates/JobSickDay.vue'
import JobBriefing from '~/components/templates/JobBriefing.vue'
import JobPublication from '~/components/templates/JobPublication.vue'
import type { SavedJobView } from '~/lib/job-management'
import { useInstallation } from '~/composables/useInstallation'
import { useRoute, useRouter } from '#app'
import { Search } from 'lucide-vue-next'
import { computed, onScopeDispose, ref, shallowRef, watch } from 'vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import JobRow from '~/components/molecules/JobRow.vue'
import DetailInspector from '~/components/organisms/DetailInspector.vue'
import JobFilters from '~/components/organisms/JobFilters.vue'
import JobAcceptance from '~/components/organisms/JobAcceptance.vue'
import { acceptOffer, inspectOffer, claimConsent, claimMessages, type ClaimCheck } from '~/lib/job-claim'
import JobOverview from '~/components/organisms/JobOverview.vue'
import Badge from '~/components/ui/Badge.vue'
import Button from '~/components/ui/Button.vue'
import Card from '~/components/ui/Card.vue'
import SearchField from '~/components/atoms/SearchField.vue'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import {
  discoverJobs,
  discoveryFilters,
  defaultJobFilters,
  jobError,
  jobId,
  jobStatus,
  readJob,
  type JobCard,
  type JobCursor,
  type JobDetail,
  type JobError,
} from '~/lib/jobs'

const client = usePortal()
const { authenticated, session, permissions } = usePortalAuth()
const route = useRoute()
const router = useRouter()
const actor = computed(() => (authenticated.value ? session.value?.user.id : undefined))
const scope = computed(() => JSON.stringify([actor.value, permissions.value]))
const selected = computed(() => jobId(route.query.job))
const search = ref('')
const query = ref('')
const history = ref(false)
const filters = ref({ ...defaultJobFilters })
let applied = { ...defaultJobFilters }
const { capabilities } = useInstallation()
const invalidRange = computed(() => {
  try {
    discoveryFilters(search.value, history.value, filters.value)
    return false
  } catch {
    return true
  }
})
function restore(view: SavedJobView) {
  const { q, include_history, ...fields } = view.filters
  filters.value = fields
  history.value = include_history
  search.value = q
  void load()
}
function reload() {
  void load()
  refresh.value++
}
function staffingChanged(id: string) {
  if (id !== selected.value) select(id)
  reload()
}
function released() {
  notice.value = 'Krankmeldung erfasst. Die freigegebenen Termine stehen als Vertretung bereit.'
  reload()
}
function resetFilters() {
  filters.value = { ...defaultJobFilters }
  search.value = ''
  history.value = false
  void load()
}
const items = shallowRef<JobCard[]>([])
const cursor = shallowRef<JobCursor | null>(null)
const loading = ref(false)
const failure = ref<JobError>()
let request: AbortController | undefined

function select(id?: string) {
  void router.replace({ query: { ...route.query, job: id } })
}

async function load(append = false) {
  if (!append && invalidRange.value) return
  if (append && (!cursor.value || loading.value)) return
  request?.abort()
  request = new AbortController()
  const { signal } = request
  if (!append) {
    items.value = []
    cursor.value = null
    query.value = search.value.trim()
    applied = { ...filters.value }
  }
  failure.value = undefined
  loading.value = true
  try {
    if (!client || !actor.value || !session.value) {
      failure.value = 'denied'
      return
    }
    const page = await discoverJobs(
      client,
      session.value,
      query.value,
      history.value,
      cursor.value,
      items.value,
      signal,
      applied,
    )
    if (signal.aborted) return
    items.value = [...items.value, ...page.items]
    cursor.value = page.next_cursor
  } catch (error) {
    if (signal.aborted) return
    failure.value = jobError(error)
    cursor.value = null
    if (failure.value === 'denied') items.value = []
  } finally {
    if (!signal.aborted) loading.value = false
  }
}

watch(
  [scope, session],
  () => {
    resetFilters()
  },
  { immediate: true, flush: 'sync' },
)
onScopeDispose(() => request?.abort())

// Exact dispatch access can be granted even when discovery isn't available.
const detail = shallowRef<JobDetail>()
const detailError = ref<JobError>()
const refresh = ref(0)
const review = shallowRef<ClaimCheck>()
const reviewError = ref<JobError>()
const agreed = ref(false)
const busy = ref(false)
const notice = ref('')
let attempt: { key: string; consent: string } | undefined
let current: AbortSignal | undefined
async function accept() {
  const job = detail.value
  const owner = session.value
  const signal = current
  if (
    !owner ||
    !client ||
    !job ||
    !signal ||
    signal.aborted ||
    !actor.value ||
    busy.value ||
    !agreed.value ||
    review.value?.state !== 'ready'
  )
    return
  const consent = claimConsent(job, owner.user.id)
  if (attempt?.consent !== consent) attempt = { key: crypto.randomUUID(), consent }
  busy.value = true
  try {
    const result = await acceptOffer(
      { client, session: owner, permissions: permissions.value, signal },
      job,
      consent,
      attempt.key,
    )
    if (signal.aborted) return
    notice.value = claimMessages[result]
    agreed.value = false
    if (result === 'confirmed' || result === 'already_assigned') {
      attempt = undefined
      void load()
      refresh.value++
    } else review.value = { state: result === 'conflict' ? 'conflict' : 'closed' }
  } catch {
    if (!signal.aborted)
      notice.value = 'Annahme nicht bestätigt. Prüfe den Status oder wiederhole die Anfrage.'
  } finally {
    if (!signal.aborted) busy.value = false
  }
}
watch(
  [scope, selected],
  () => {
    notice.value = ''
    attempt = undefined
  },
  { flush: 'sync' },
)
watch(
  [scope, selected, refresh, session],
  async ([, id], _, cleanup) => {
    detail.value = undefined
    review.value = undefined
    reviewError.value = undefined
    agreed.value = busy.value = false
    detailError.value = undefined
    if (!id || !client || !actor.value || !session.value) {
      detailError.value = 'denied'
      return
    }
    const controller = new AbortController()
    cleanup(() => controller.abort())
    try {
      const owner = session.value
      current = controller.signal
      const result = await readJob(client, owner, id, controller.signal)
      if (controller.signal.aborted) return
      detail.value = result
      if (result.dispatch_only) return
      try {
        const checked = await inspectOffer(
          { client, session: owner, signal: controller.signal, permissions: permissions.value },
          result,
        )
        if (!controller.signal.aborted) review.value = checked
      } catch (error) {
        if (!controller.signal.aborted) reviewError.value = jobError(error)
      }
    } catch (error) {
      if (!controller.signal.aborted) detailError.value = jobError(error)
    }
  },
  { immediate: true, flush: 'sync' },
)
function toggleHistory() {
  history.value = !history.value
  void load()
}
</script>

<template>
  <div class="flex items-start gap-6">
    <section class="grid min-w-0 flex-1 gap-5" aria-label="Auftragsübersicht">
      <form class="flex flex-wrap gap-2" role="search" @submit.prevent="load()">
        <SearchField
          v-model="search"
          maxlength="160"
          class="min-w-40 flex-1"
          placeholder="Aufträge durchsuchen"
          label="Aufträge durchsuchen"
        />
        <Button type="submit" :disabled="invalidRange"><Search aria-hidden="true" />Suchen</Button>
        <Button
          variant="outline"
          type="button"
          :aria-pressed="history"
          class="aria-pressed:bg-secondary"
          :disabled="invalidRange"
          @click="toggleHistory"
        >
          Verlauf einbeziehen
        </Button>
        <JobFilters v-model="filters" :invalid="invalidRange" @reset="resetFilters" />
      </form>
      <JobViews
        v-model="filters"
        :invalid="invalidRange"
        :search="search"
        :history="history"
        @apply="restore"
      />
      <Card class="min-w-0 space-y-3">
        <header class="flex flex-wrap items-center justify-between gap-2">
          <h2 class="font-semibold">{{ history ? 'Aufträge mit Verlauf' : 'Offene Aufträge' }}</h2>
          <span v-if="items.length" class="text-xs text-muted-foreground" aria-live="polite"
            >{{ items.length }} geladen</span
          >
        </header>
        <ul v-if="items.length" class="divide-y divide-hairline">
          <JobRow
            v-for="item in items"
            :key="item.id"
            :job="item"
            :selected="selected === item.id"
            @select="select"
          />
        </ul>
        <AsyncState v-if="loading" state="loading" />
        <AsyncState v-else-if="failure" :state="failure" @retry="load()" />
        <AsyncState v-else-if="!items.length" state="empty" message="Keine passenden Aufträge gefunden." />
        <Button v-else-if="cursor" variant="outline" class="w-full" @click="load(true)"
          >Weitere Aufträge laden</Button
        >
      </Card>
    </section>
    <DetailInspector
      :open="route.query.job !== undefined"
      :title="detail?.title || 'Auftragsdetails'"
      @update:open="!$event && select()"
    >
      <template v-if="detail" #metadata>
        <Badge>{{ jobStatus[detail.status] }}</Badge>
        <Badge v-if="detail.company_internal" variant="secondary">Intern</Badge>
      </template>
      <template v-if="detail">
        <JobOverview
          :job="detail"
          :allocation="review?.state === 'accepted' ? review.allocation : undefined"
          :verified="!!review || !!detail.dispatch_only"
        />
        <JobAcceptance
          v-if="review"
          v-model="agreed"
          :version="detail.terms_version"
          :review="review"
          :notice="notice"
          :busy="busy"
          @accept="accept"
          @retry="refresh++"
        />
        <AsyncState v-else-if="!detail.dispatch_only" :state="reviewError ?? 'loading'" @retry="refresh++" />
        <JobStaffing :job="detail" @changed="staffingChanged" />
        <template v-if="!detail.dispatch_only">
          <JobCommission
            v-if="
              !detail.company_internal &&
              (permissions.includes('jobs.manage') ||
                permissions.includes('finance.gross.read') ||
                permissions.includes('courses.manage')) &&
              capabilities
            "
            :key="detail.id"
            :job="detail"
            :internal="capabilities.edition === 'internal'"
            @saved="reload"
          />
          <JobLinks :job="detail.id" :lms="capabilities?.lms === true" />
          <JobRequirements
            v-if="permissions.includes('jobs.manage') && capabilities?.edition === 'internal'"
            :job="detail.id"
          />
          <JobBriefing :job="detail" />
          <JobPublication
            v-if="permissions.includes('jobs.manage') && capabilities?.edition === 'internal'"
            :job="detail.id"
            @changed="reload"
          />
          <template v-if="review?.state === 'accepted'">
            <Button variant="outline" as-child
              ><RouterLink :to="{ path: '/changes', query: { claim: review.allocation.id } }"
                >Änderungen anfragen</RouterLink
              ></Button
            >
            <JobSickDay :assignment="review.allocation" :zone="detail.time_zone" @released="released" />
          </template>
        </template>
      </template>
      <AsyncState
        v-else
        :state="detailError ?? 'loading'"
        :message="selected ? undefined : 'Der Auftragslink ist ungültig.'"
        @retry="refresh++"
      />
    </DetailInspector>
  </div>
</template>
