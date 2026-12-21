<script setup lang="ts">
import { ref, computed, watch, shallowRef } from 'vue'
import { useRouter } from '#app'
import { RouterLink } from 'vue-router'
import { useScopedRpc } from '~/composables/useScopedRpc'
import { useScopedRead } from '~/composables/useScopedRead'
import { usePortalAuth } from '~/composables/usePortalAuth'
import { useInstallation } from '~/composables/useInstallation'
import {
  changeRights,
  fetchCases,
  fetchCandidates,
  fetchWithdrawals,
  changeStatus,
  releaseStatus,
  createForm,
  saveChange,
  type ChangeCandidate,
  type ChangeScope,
  type ChangeForm,
  type AssignmentChangeCaseCursor,
} from '~/lib/assignment-changes'
import { shortInstant, commandFailure, requestKey } from '~/lib/review-command'
import AssignmentEditor from '~/components/organisms/AssignmentEditor.vue'
import CasePagination from '~/components/molecules/CasePagination.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import Button from '~/components/ui/Button.vue'
import Badge from '~/components/ui/Badge.vue'
import Card from '~/components/ui/Card.vue'
import SearchField from '~/components/atoms/SearchField.vue'
const props = defineProps<{ scope: ChangeScope; history: boolean; begin: boolean; cancel: boolean }>()
const router = useRouter()
const { permissions } = usePortalAuth()
const { capabilities } = useInstallation()
const manage = computed(() => permissions.value.includes('jobs.manage'))
const { request, online, refresh } = useScopedRpc()
const selected = shallowRef<ChangeCandidate>()
const form = ref<ChangeForm>()
const filter = ref('')
const busy = ref(false)
const failure = ref<ReturnType<typeof commandFailure>>()
const picking = ref(props.begin)
const releases = ref(false)
const cursors = ref<AssignmentChangeCaseCursor[]>([])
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
const { value: withdrawals, state: withdrawState } = useScopedRead(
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
const next = computed(() => (releases.value ? withdrawals.value : cases.value)?.next_cursor)
function forward() {
  if (next.value) cursors.value.push(next.value)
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
  const row = selected.value,
    data = form.value,
    rpc = request.value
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
    <div class="flex flex-wrap gap-2">
      <Button
        v-for="view in [false, true]"
        :key="String(view)"
        as-child
        :variant="view === props.history && !picking && !releases ? 'default' : 'outline'"
        ><RouterLink :to="location(view)" @click="changeTab(false)">{{
          view ? 'Verlauf' : 'Offene Änderungen'
        }}</RouterLink></Button
      >
      <Button
        v-if="!scoped"
        :variant="releases ? 'default' : 'outline'"
        :aria-pressed="releases"
        @click="changeTab(!releases)"
        >Rücktritte</Button
      >
      <Button
        v-if="!props.history && !picking"
        variant="outline"
        @click="beginPicking"
        >Änderung vorbereiten</Button
      >
      <Button v-if="scoped" as-child variant="link"
        ><RouterLink to="/changes">Alle Aufträge</RouterLink></Button
      >
      <Button v-if="capabilities?.lms" as-child variant="link"
        ><RouterLink to="/delivery">Klassenbuch</RouterLink></Button
      >
    </div>
    <AsyncState
      v-if="!online"
      state="unavailable"
      message="Auftragsänderungen sind nur online verfügbar."
      @retry="refresh"
    />
    <template v-else-if="picking">
      <h2 class="text-lg font-semibold">Auftrag auswählen</h2>
      <AsyncState v-if="!options" :state="pickerState" @retry="reloadPicker" />
      <template v-else>
        <SearchField
          v-if="options.length > 1"
          v-model="filter"
          label="Auftrag oder Lehrkraft suchen"
          placeholder="Auftrag oder Lehrkraft"
        />
        <AsyncState
          v-if="!visible.length"
          state="empty"
          message="Keine passenden Aufträge für Änderungen freigegeben."
        />
        <Card
          v-for="opt in visible"
          :key="opt.claim_id"
          class="flex items-center justify-between flex-wrap gap-3"
        >
          <div class="min-w-0 wrap-anywhere">
            <h3 class="font-semibold">{{ opt.title }}</h3>
            <p class="text-sm text-muted-foreground">{{ opt.lecturer_name }}</p>
          </div>
          <Button variant="outline" :disabled="busy" @click="start(opt)">Auswählen</Button>
        </Card>
      </template>
      <AssignmentEditor
        v-if="selected && form"
        v-model="form"
        :item="selected"
        :stale="false"
        :manage="manage"
        :busy="busy"
        :failure="failure"
        @close="selected = undefined"
        @save="submit"
        @refresh="review"
      />
    </template>
    <template v-else-if="releases">
      <AsyncState v-if="!withdrawals" :state="withdrawState" @retry="refresh" />
      <AsyncState v-else-if="!withdrawals.items.length" state="empty" message="Keine Rücktrittsanfragen." />
      <template v-else>
        <Card v-for="w in withdrawals.items" :key="w.id" class="flex flex-wrap justify-between gap-3">
          <div class="min-w-0 wrap-anywhere">
            <Badge>{{ releaseStatus[w.status] }}</Badge>
            <h3 class="mt-2 font-semibold">{{ w.job_title }}</h3>
            <p class="text-sm text-muted-foreground">
              {{ w.lecturer_name }} · {{ shortInstant(w.created_at) }}
            </p>
          </div>
          <Button as-child variant="outline"
            ><RouterLink
              :to="
                w.can_review && manage
                  ? { path: '/job-board', query: { job: w.job_id, withdrawal: w.id } }
                  : { path: '/orders', query: { job: w.job_id } }
              "
              >Auftrag öffnen</RouterLink
            ></Button
          >
        </Card>
      </template>
    </template>
    <AsyncState v-else-if="!cases" :state="caseState" @retry="reload" />
    <AsyncState
      v-else-if="!cases.items.length"
      state="empty"
      message="Keine Auftragsänderungen in dieser Ansicht."
    />
    <Card v-else class="divide-y divide-hairline p-0">
      <RouterLink
        v-for="row in cases.items"
        :key="row.id"
        :to="'/changes/' + row.id"
        class="grid gap-1 p-4 hover:bg-accent wrap-anywhere first:rounded-t-xl last:rounded-b-xl"
      >
        <div class="flex flex-wrap items-center gap-2">
          <Badge>{{ changeStatus[row.status] }}</Badge>
          <Badge v-if="row.proposed.cancel" variant="destructive">Stornierung</Badge>
          <Badge v-if="row.awaiting_coordination" variant="outline">Abstimmung offen</Badge>
          <span class="text-sm text-muted-foreground">{{
            shortInstant(row.created_at, row.original.time_zone)
          }}</span>
        </div>
        <strong>{{ row.original.title }}</strong>
        <p v-if="row.lecturer_name" class="text-sm text-muted-foreground">{{ row.lecturer_name }}</p>
        <p class="line-clamp-2 text-sm">{{ row.reason }}</p>
      </RouterLink>
    </Card>
    <CasePagination v-if="!picking" :page="page" :more="!!next" @previous="cursors.pop()" @next="forward" />
  </div>
</template>
