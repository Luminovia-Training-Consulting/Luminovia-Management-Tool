<script setup lang="ts">
import { useRoute, useRouter } from '#app'
import { Search } from 'lucide-vue-next'
import { computed, onScopeDispose, ref, shallowRef, watch } from 'vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import JobRow from '~/components/molecules/JobRow.vue'
import DetailInspector from '~/components/organisms/DetailInspector.vue'
import JobOverview from '~/components/organisms/JobOverview.vue'
import Badge from '~/components/ui/Badge.vue'
import Button from '~/components/ui/Button.vue'
import Card from '~/components/ui/Card.vue'
import SearchField from '~/components/atoms/SearchField.vue'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import {
  discoverJobs,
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
const items = shallowRef<JobCard[]>([])
const cursor = shallowRef<JobCursor | null>(null)
const loading = ref(false)
const failure = ref<JobError>()
let request: AbortController | undefined

function select(id?: string) {
  void router.replace({ query: { ...route.query, job: id } })
}

async function load(append = false) {
  if (append && (!cursor.value || loading.value)) return
  request?.abort()
  request = new AbortController()
  const { signal } = request
  if (!append) {
    items.value = []
    cursor.value = null
    query.value = search.value.trim()
  }
  failure.value = undefined
  loading.value = true
  try {
    if (!client || !actor.value) {
      failure.value = 'denied'
      return
    }
    const page = await discoverJobs(client, query.value, history.value, cursor.value, items.value, signal)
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
  scope,
  () => {
    search.value = ''
    history.value = false
    void load()
  },
  { immediate: true },
)
onScopeDispose(() => request?.abort())

// Exact dispatch access can be granted even when discovery isn't available.
const detail = shallowRef<JobDetail>()
const detailError = ref<JobError>()
const refresh = ref(0)
watch(
  [scope, selected, refresh],
  async ([, id], _, cleanup) => {
    detail.value = undefined
    detailError.value = undefined
    if (!id || !client || !actor.value) {
      detailError.value = 'denied'
      return
    }
    const controller = new AbortController()
    cleanup(() => controller.abort())
    try {
      const result = await readJob(client, id, controller.signal)
      if (!controller.signal.aborted) detail.value = result
    } catch (error) {
      if (!controller.signal.aborted) detailError.value = jobError(error)
    }
  },
  { immediate: true },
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
        <Button type="submit"><Search aria-hidden="true" />Suchen</Button>
        <Button
          variant="outline"
          type="button"
          :aria-pressed="history"
          class="aria-pressed:bg-secondary"
          @click="toggleHistory"
        >
          Verlauf einbeziehen
        </Button>
      </form>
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
      <JobOverview v-if="detail" :job="detail" />
      <AsyncState
        v-else
        :state="detailError ?? 'loading'"
        :message="selected ? undefined : 'Der Auftragslink ist ungültig.'"
        @retry="refresh++"
      />
    </DetailInspector>
  </div>
</template>
