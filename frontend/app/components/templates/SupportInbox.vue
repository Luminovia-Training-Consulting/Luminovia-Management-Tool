<script setup lang="ts">
import Disclosure from '~/components/ui/Disclosure.vue'
import { useRoute, useRouter } from '#app'
import { computed, ref, shallowRef, watch, onScopeDispose } from 'vue'
import { adminFailure } from '~/lib/admin'
import { categories, priorities, states, inbox, type Desk, type Cursor, type Inbox } from '~/lib/support'
import Button from '~/components/ui/Button.vue'
import Select from '~/components/ui/Select.vue'
import Card from '~/components/ui/Card.vue'
import Badge from '~/components/ui/Badge.vue'
import Tabs from '~/components/ui/Tabs.vue'
import SearchField from '~/components/atoms/SearchField.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
const props = defineProps<{ ctx: Desk; base: string }>()
const route = useRoute()
const router = useRouter()
const queues = [
  { value: 'active', label: 'Aktiv' },
  { value: 'waiting_for_user', label: 'Rückmeldung ausstehend' },
  { value: 'finished', label: 'Abgeschlossen' },
  { value: 'all', label: 'Alle Tickets' },
] as const
const choices: Record<string, string> = props.ctx.staff
  ? { active: 'Aktiv', finished: 'Abgeschlossen', ...states }
  : states
const initialSearch = typeof route.query.q === 'string' ? route.query.q.slice(0, 200) : ''
const initialStatus =
  typeof route.query.status === 'string' &&
  (route.query.status === '' || Object.hasOwn(choices, route.query.status))
    ? route.query.status
    : props.ctx.staff
      ? 'active'
      : ''
const draft = ref({ search: initialSearch, status: initialStatus })
const applied = ref({ search: initialSearch, status: initialStatus })
const stack = ref<NonNullable<Cursor>[]>([])
const data = shallowRef<Inbox>()
const error = ref<'unavailable' | 'denied'>()
const busy = ref(false)
const ctrl = new AbortController()
let run = 0
let timer: ReturnType<typeof setTimeout> | undefined
onScopeDispose(() => {
  clearTimeout(timer)
  ctrl.abort()
})
async function load(cursors = stack.value) {
  const id = ++run
  busy.value = true
  error.value = undefined
  const signal = AbortSignal.any([ctrl.signal, props.ctx.signal])
  try {
    const { search, status } = applied.value
    const result = await inbox({ ...props.ctx, signal }, search, status, cursors.at(-1) ?? null)
    if (signal.aborted || id !== run) return
    data.value = result
    stack.value = cursors
  } catch (cause) {
    if (!signal.aborted && id === run) {
      data.value = undefined
      error.value = adminFailure(cause)
    }
  } finally {
    if (id === run) busy.value = false
  }
}
void load()
function apply() {
  clearTimeout(timer)
  const search = draft.value.search.trim()
  const status = draft.value.status
  if (search === applied.value.search && status === applied.value.status) return
  applied.value = { search, status }
  void router.replace({
    path: props.base,
    query: { q: applied.value.search || undefined, status: applied.value.status },
  })
  void load([])
}
// Filters apply instantly: status changes at once, typing settles after a short pause.
watch(
  () => draft.value.status,
  () => apply(),
)
watch(
  () => draft.value.search,
  () => {
    clearTimeout(timer)
    timer = setTimeout(apply, 250)
  },
)
function reset() {
  draft.value = { search: '', status: '' }
}
const queue = computed({
  get: () => draft.value.status || 'all',
  set: (value: string | undefined) => {
    draft.value.status = !value || value === 'all' ? '' : value
  },
})
const filtered = computed(() => Boolean(applied.value.search) || Boolean(applied.value.status))
const empty = computed(() => {
  const { search, status } = applied.value
  if (search)
    return `Keine Tickets zu „${search}“ gefunden. Prüfe die Schreibweise oder wähle einen anderen Status.`
  if (status === 'active') return 'Keine aktiven Tickets – das Team ist auf dem neuesten Stand.'
  if (status === 'waiting_for_user') return 'Aktuell wartet kein Ticket auf eine Rückmeldung.'
  if (status === 'finished') return 'Noch keine abgeschlossenen Tickets.'
  if (status) return `Keine Tickets mit dem Status „${choices[status]}“.`
  return 'Es gibt noch keine Tickets.'
})
function statusVariant(state: keyof typeof states) {
  if (state === 'resolved') return 'success'
  if (state === 'closed') return 'secondary'
  if (state === 'waiting_for_user') return 'warning'
  if (state === 'in_progress') return 'info'
  return 'default'
}
</script>
<template>
  <Disclosure
    v-if="ctx.staff && ctx.context.report.length"
    trigger-class="font-medium"
    label="Auswertung nach Kategorie"
  >
    <ul class="grid gap-1 py-2 text-sm">
      <li v-for="row in ctx.context.report" :key="row.category">
        {{ categories[row.category] }} · {{ row.outstanding }} von {{ row.total }} offen
        <span v-if="row.resolution_hours !== null"
          >· Ø {{ row.resolution_hours }} Stunden bis zur Lösung</span
        >
      </li>
    </ul>
  </Disclosure>
  <Card accent="pink" class="rounded-2xl p-4">
    <form class="grid min-w-0 gap-3" role="search" aria-label="Tickets filtern" @submit.prevent="apply">
      <Tabs
        v-if="ctx.staff"
        v-model="queue"
        label="Ticket-Warteschlange"
        :items="queues"
        list-class="w-full sm:w-auto"
      />
      <div class="grid min-w-0 gap-2 sm:grid-cols-2">
        <SearchField
          v-model="draft.search"
          label="Tickets suchen"
          maxlength="200"
          placeholder="Tickets suchen"
        />
        <Select v-model="draft.status" aria-label="Status"
          ><option value="">Alle Status</option>
          <option v-for="(label, key) in choices" :key="key" :value="key">{{ label }}</option></Select
        >
      </div>
    </form>
  </Card>
  <AsyncState v-if="error" :state="error" @retry="load()" />
  <AsyncState v-else-if="!data" state="loading" />
  <div v-else-if="!data.items.length" class="grid justify-items-center gap-2">
    <AsyncState state="empty" :message="empty" />
    <Button v-if="filtered" variant="outline" shape="pill" @click="reset">Filter zurücksetzen</Button>
  </div>
  <Card
    v-else
    accent="pink"
    class="min-w-0 overflow-hidden rounded-2xl p-0 transition-opacity"
    :class="{ 'opacity-60': busy }"
    :aria-busy="busy"
    ><ul class="divide-y divide-hairline/80">
      <li v-for="item in data.items" :key="item.id">
        <Button
          as-child
          variant="ghost"
          class="h-auto w-full justify-start rounded-none p-4 text-left whitespace-normal"
        >
          <NuxtLink
            :to="{
              path: base + '/' + item.id,
              query: { q: applied.search || undefined, status: applied.status },
            }"
          >
            <span class="grid min-w-0 flex-1 gap-1 wrap-anywhere"
              ><strong class="font-display">{{ item.title }}</strong>
              <span class="text-xs font-normal text-muted-foreground tabular-nums"
                >{{ item.requester_name }} · {{ categories[item.category] }} ·
                {{ priorities[item.priority] }} · {{ new Date(item.updated_at).toLocaleString('de') }}</span
              >
              <span v-if="ctx.staff && item.assigned_name" class="text-sm">{{
                item.assigned_name
              }}</span> </span
            ><Badge :variant="statusVariant(item.status)">{{ states[item.status] }}</Badge>
          </NuxtLink></Button
        >
      </li>
    </ul></Card
  >
  <div v-if="data" class="flex flex-wrap items-center gap-2">
    <Button variant="outline" shape="pill" :disabled="!stack.length" @click="load(stack.slice(0, -1))"
      >Zurück</Button
    >
    <Button variant="tinted" shape="pill" @click="load()">Aktualisieren</Button>
    <Button
      variant="outline"
      shape="pill"
      :disabled="!data.next_cursor"
      @click="data.next_cursor && load([...stack, data.next_cursor])"
      >Weiter</Button
    >
  </div>
</template>
