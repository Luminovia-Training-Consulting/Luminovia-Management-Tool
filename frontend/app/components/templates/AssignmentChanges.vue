<script setup lang="ts">
import { useRouter } from '#app'
import { Download } from 'lucide-vue-next'
import { computed, ref, shallowRef, watch } from 'vue'
import { RouterLink } from 'vue-router'
import PageHeader from '~/components/atoms/PageHeader.vue'
import SearchField from '~/components/atoms/SearchField.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import CasePagination from '~/components/molecules/CasePagination.vue'
import AssignmentChangePicker from '~/components/organisms/AssignmentChangePicker.vue'
import AssignmentWithdrawalsList from '~/components/organisms/AssignmentWithdrawalsList.vue'
import Badge from '~/components/ui/Badge.vue'
import Button from '~/components/ui/Button.vue'
import Card from '~/components/ui/Card.vue'
import Select from '~/components/ui/Select.vue'
import { useInstallation } from '~/composables/useInstallation'
import { usePortalAuth } from '~/composables/usePortalAuth'
import { useScopedRead } from '~/composables/useScopedRead'
import { useScopedRpc } from '~/composables/useScopedRpc'
import {
  changeRights,
  changeStatus,
  createForm,
  fetchCandidates,
  fetchCases,
  fetchWithdrawals,
  releaseStatus,
  saveChange,
  type AssignmentChangeCaseCursor,
  type ChangeCandidate,
  type ChangeForm,
  type ChangeScope,
} from '~/lib/assignment-changes'
import { downloadCsv } from '~/lib/csv-export'
import { commandFailure, requestKey, shortInstant } from '~/lib/review-command'

const props = defineProps<{ scope: ChangeScope; history: boolean; begin: boolean; cancel: boolean }>()
const router = useRouter()
const { permissions } = usePortalAuth()
const { capabilities } = useInstallation()
const manage = computed(() => permissions.value.includes('jobs.manage'))
const { request, online, refresh } = useScopedRpc()
const selected = shallowRef<ChangeCandidate>()
const form = ref<ChangeForm>()
const filter = ref('')
const listSearch = ref('')
const statusFilter = ref<'all' | keyof typeof changeStatus>('all')
const busy = ref(false)
const failure = ref<ReturnType<typeof commandFailure>>()
function statusVariant(status: keyof typeof changeStatus) {
  if (status === 'accepted' || status === 'applied') return 'success'
  if (status === 'rejected') return 'destructive'
  if (status === 'withdrawn' || status === 'draft') return 'secondary'
  return 'warning'
}
const picking = ref(props.begin)
const releases = ref(false)
const cursors = shallowRef<AssignmentChangeCaseCursor[]>([])
const scopeKey = computed(() =>
  JSON.stringify([props.scope.job, props.scope.claim, props.history, props.begin, props.cancel]),
)
const page = computed(() => cursors.value.length + 1)
const cursor = computed(() => cursors.value.at(-1))
const rowKey = computed(() => scopeKey.value + JSON.stringify(cursor.value ?? null))
const scoped = computed(() => !!(props.scope.job || props.scope.claim))
let key = requestKey()

watch(
  [request, scopeKey],
  () => {
    selected.value = form.value = failure.value = undefined
    picking.value = props.begin
    busy.value = releases.value = false
    cursors.value = []
    filter.value = ''
    listSearch.value = ''
    statusFilter.value = 'all'
    key = requestKey()
  },
  { flush: 'sync' },
)

const {
  value: cases,
  state: caseState,
  reload,
} = useScopedRead(
  request,
  () => (releases.value || picking.value ? '' : rowKey.value),
  (rpc) => fetchCases(rpc, props.scope, props.history, cursor.value),
  30_000,
)
const {
  value: withdrawals,
  state: withdrawState,
  reload: reloadWithdrawals,
} = useScopedRead(
  request,
  () => (releases.value ? rowKey.value : ''),
  (rpc) => fetchWithdrawals(rpc, props.history, cursor.value),
)
const {
  value: options,
  state: pickerState,
  reload: reloadPicker,
} = useScopedRead(
  request,
  () => (picking.value ? scopeKey.value : ''),
  (rpc) => fetchCandidates(rpc, props.scope),
)
const visible = computed(() => {
  const match = filter.value.trim().toLocaleLowerCase('de')
  return (
    options.value?.filter(
      (opt) =>
        (!props.cancel || !opt.shared_schedule_only) &&
        [opt.title, opt.lecturer_name].some((text) => text.toLocaleLowerCase('de').includes(match)),
    ) ?? []
  )
})
const filteredCases = computed(() => {
  const items = cases.value?.items ?? []
  const needle = listSearch.value.trim().toLocaleLowerCase('de')
  return items.filter((row) => {
    if (statusFilter.value !== 'all' && row.status !== statusFilter.value) return false
    if (!needle) return true
    return [row.original.title, row.lecturer_name ?? '', row.reason ?? ''].some((text) =>
      text.toLocaleLowerCase('de').includes(needle),
    )
  })
})
const filteredWithdrawals = computed(() => {
  const data = withdrawals.value
  if (!data) return undefined
  const needle = listSearch.value.trim().toLocaleLowerCase('de')
  if (!needle) return data
  return {
    ...data,
    items: data.items.filter((row) =>
      [row.job_title, row.lecturer_name, releaseStatus[row.status]].some((text) =>
        text.toLocaleLowerCase('de').includes(needle),
      ),
    ),
  }
})
const hasExportableRows = computed(() =>
  releases.value ? Boolean(filteredWithdrawals.value?.items.length) : filteredCases.value.length > 0,
)
function exportCurrentCsv() {
  if (releases.value) {
    const items = filteredWithdrawals.value?.items ?? []
    if (!items.length) return
    downloadCsv(
      'luminovia-ruecktritte.csv',
      ['Auftrag', 'Lehrkraft', 'Status', 'Erstellt am', 'Abgeschlossen am', 'ID'],
      items.map((row) => [
        row.job_title,
        row.lecturer_name,
        releaseStatus[row.status],
        row.created_at,
        row.resolved_at ?? '',
        row.id,
      ]),
    )
    return
  }
  if (!filteredCases.value.length) return
  downloadCsv(
    'luminovia-auftragsaenderungen.csv',
    ['Titel', 'Lehrkraft', 'Status', 'Stornierung', 'Grund', 'Erstellt am', 'ID'],
    filteredCases.value.map((row) => [
      row.original.title,
      row.lecturer_name ?? '',
      changeStatus[row.status],
      row.proposed.cancel ? 'Ja' : 'Nein',
      row.reason ?? '',
      shortInstant(row.created_at, row.original.time_zone),
      row.id,
    ]),
  )
}
const next = computed(() => (releases.value ? withdrawals.value : cases.value)?.next_cursor)

function forward() {
  if (next.value) cursors.value = [...cursors.value, next.value]
}
function backward() {
  cursors.value = cursors.value.slice(0, -1)
}
function beginPicking() {
  picking.value = true
  releases.value = false
}
function changeTab(withdrawal: boolean) {
  cursors.value = []
  releases.value = withdrawal
  picking.value = false
  filter.value = ''
  listSearch.value = ''
  statusFilter.value = 'all'
}
function start(opt: ChangeCandidate) {
  if (!changeRights(opt, manage.value).active || busy.value) return
  selected.value = opt
  form.value = createForm(opt)
  if (props.cancel && !opt.shared_schedule_only) form.value.cancel = true
  failure.value = undefined
}
watch(options, (list) => {
  if (props.begin && list?.length === 1 && (!props.cancel || !list[0]!.shared_schedule_only)) start(list[0]!)
})
async function submit() {
  const row = selected.value
  const data = form.value
  const rpc = request.value
  if (
    !row ||
    !data ||
    !rpc ||
    busy.value ||
    (failure.value && ['denied', 'conflict'].includes(failure.value.key))
  )
    return
  busy.value = true
  try {
    const id = await saveChange(rpc, row, data, manage.value, key([row.claim_id, data]))
    if (rpc === request.value && row === selected.value) await router.push('/changes/' + id)
  } catch (error) {
    if (rpc !== request.value || row !== selected.value) return
    failure.value = commandFailure(error)
    if (failure.value.key === 'denied') refresh()
  } finally {
    if (rpc === request.value) busy.value = false
  }
}
function review() {
  selected.value = undefined
  reloadPicker()
}
function location(all: boolean) {
  const query = {
    job: props.scope.job ?? undefined,
    claim: props.scope.claim ?? undefined,
    view: all ? 'history' : undefined,
  }
  return { path: '/changes', query }
}
</script>

<template>
  <div class="grid min-w-0 gap-4">
    <PageHeader
      :level="2"
      accent="yellow"
      eyebrow="Auftragsänderungen"
      title="Änderungen & Rücktritte"
      description="Termin- und Honoraränderungen abstimmen, vorbereiten und dokumentieren."
    >
      <template #actions>
        <Button v-if="!props.history && !picking" variant="accent" shape="pill" @click="beginPicking"
          >Änderung vorbereiten</Button
        >
        <Button v-if="scoped" as-child variant="outline" shape="pill">
          <RouterLink to="/changes">Alle Aufträge</RouterLink>
        </Button>
        <Button v-if="capabilities?.lms" as-child variant="tinted" shape="pill">
          <RouterLink to="/delivery">Klassenbuch</RouterLink>
        </Button>
      </template>
    </PageHeader>
    <div
      class="flex flex-wrap items-center justify-between gap-2 rounded-2xl border border-hairline/80 bg-surface-muted/40 p-2"
    >
      <div class="flex flex-wrap items-center gap-2">
        <Button
          v-for="view in [false, true]"
          :key="String(view)"
          as-child
          shape="pill"
          size="sm"
          :variant="view === props.history && !picking && !releases ? 'default' : 'ghost'"
        >
          <RouterLink :to="location(view)" @click="changeTab(false)">{{
            view ? 'Verlauf' : 'Offene Änderungen'
          }}</RouterLink>
        </Button>
        <Button
          v-if="!scoped"
          shape="pill"
          size="sm"
          :variant="releases ? 'default' : 'ghost'"
          :aria-pressed="releases"
          @click="changeTab(!releases)"
          >Rücktritte</Button
        >
      </div>
      <Button
        v-if="!picking"
        type="button"
        variant="outline"
        size="sm"
        shape="pill"
        :disabled="!hasExportableRows"
        @click="exportCurrentCsv"
      >
        <Download aria-hidden="true" />
        CSV-Export
      </Button>
    </div>
    <div v-if="online && !picking" class="grid gap-3 sm:grid-cols-[minmax(0,1fr)_auto]">
      <SearchField
        v-model="listSearch"
        label="Einträge durchsuchen"
        placeholder="Titel, Lehrkraft oder Grund suchen"
      />
      <Select v-if="!releases" v-model="statusFilter" aria-label="Status filtern">
        <option value="all">Alle Status</option>
        <option v-for="(label, statusKey) in changeStatus" :key="statusKey" :value="statusKey">
          {{ label }}
        </option>
      </Select>
    </div>
    <AsyncState
      v-if="!online"
      state="unavailable"
      message="Auftragsänderungen sind nur online verfügbar."
      @retry="refresh"
    />
    <AssignmentChangePicker
      v-else-if="picking"
      v-model:filter="filter"
      v-model:form="form"
      :options="options"
      :visible="visible"
      :picker-state="pickerState"
      :selected="selected"
      :manage="manage"
      :busy="busy"
      :failure="failure"
      @reload="reloadPicker"
      @start="start"
      @close="selected = undefined"
      @save="submit"
      @refresh="review"
    />
    <AssignmentWithdrawalsList
      v-else-if="releases"
      :withdrawals="filteredWithdrawals"
      :state="withdrawState"
      :manage="manage"
      @retry="reloadWithdrawals"
    />
    <AsyncState v-else-if="!cases" :state="caseState" @retry="reload" />
    <AsyncState
      v-else-if="!filteredCases.length"
      state="empty"
      message="Keine Auftragsänderungen in dieser Ansicht."
    />
    <Card v-else accent="yellow" class="divide-y divide-hairline/80 overflow-hidden rounded-2xl p-0">
      <RouterLink
        v-for="row in filteredCases"
        :key="row.id"
        :to="'/changes/' + row.id"
        class="list-row-virtual grid gap-1 px-5 py-4 transition-colors hover:bg-surface-muted/60 wrap-anywhere"
      >
        <div class="flex flex-wrap items-center gap-2">
          <Badge :variant="statusVariant(row.status)">{{ changeStatus[row.status] }}</Badge>
          <Badge v-if="row.proposed.cancel" variant="destructive">Stornierung</Badge>
          <Badge v-if="row.awaiting_coordination" variant="outline">Abstimmung offen</Badge>
          <span class="text-sm text-muted-foreground tabular-nums">{{
            shortInstant(row.created_at, row.original.time_zone)
          }}</span>
        </div>
        <strong>{{ row.original.title }}</strong>
        <p v-if="row.lecturer_name" class="text-sm text-muted-foreground">{{ row.lecturer_name }}</p>
        <p class="line-clamp-2 text-sm">{{ row.reason }}</p>
      </RouterLink>
    </Card>
    <CasePagination v-if="!picking" :page="page" :more="!!next" @previous="backward" @next="forward" />
  </div>
</template>
