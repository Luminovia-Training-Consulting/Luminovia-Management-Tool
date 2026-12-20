<script setup lang="ts">
import { computed, onScopeDispose, ref, shallowRef, watch } from 'vue'
import { RefreshCw } from 'lucide-vue-next'
import AsyncState from '~/components/molecules/AsyncState.vue'
import PeopleRow from '~/components/molecules/PeopleRow.vue'
import Button from '~/components/ui/Button.vue'
import Card from '~/components/ui/Card.vue'
import SearchField from '~/components/atoms/SearchField.vue'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import {
  readAccounts,
  accountLimit,
  canManageSetup,
  canInspect,
  canResend,
  peopleLimit,
  readPeople,
  resendSetup,
  type Person,
  type SendResult,
} from '~/lib/people-directory'

const client = usePortal()
const { session, permissions } = usePortalAuth()
const actor = computed(() => session.value?.user.id ?? '')
const inspect = computed(() => canInspect(permissions.value))
const accounts = ref(false)
const canManage = computed(() => canManageSetup(permissions.value))
const offset = ref(0)
const total = ref(0)
const search = ref('')
const rows = shallowRef<Person[]>([])
const loading = ref(false)
const failure = ref<'unavailable' | 'denied'>()
const sending = ref('')
const status = ref<Record<string, SendResult>>({})
let controller: AbortController | undefined
let timer: ReturnType<typeof setTimeout> | undefined

function cancel() {
  clearTimeout(timer)
  controller?.abort()
  sending.value = ''
}

async function load() {
  cancel()
  controller = new AbortController()
  const { signal } = controller
  loading.value = true
  rows.value = []
  failure.value = undefined
  try {
    if (!client || !actor.value) {
      failure.value = 'denied'
      return
    }
    if (accounts.value && canManage.value && session.value) {
      const page = await readAccounts(client, session.value, search.value, offset.value, signal)
      if (signal.aborted) return
      rows.value = page.rows
      total.value = page.total
    } else {
      rows.value = await readPeople(client, search.value, signal)
    }
  } catch (error) {
    if (!signal.aborted)
      failure.value = (error as { code?: string })?.code === '42501' ? 'denied' : 'unavailable'
  } finally {
    if (!signal.aborted) loading.value = false
  }
}

watch(
  [actor, inspect, canManage],
  () => {
    if (!canManage.value) accounts.value = false
    offset.value = 0
    status.value = {}
    void load()
  },
  { immediate: true, flush: 'sync' },
)
watch(search, () => {
  offset.value = 0
  cancel()
  rows.value = []
  loading.value = true
  timer = setTimeout(load, 300)
})
onScopeDispose(cancel)

function page(next: number) {
  offset.value = next
  void load()
}

function changeView() {
  accounts.value = !accounts.value
  page(0)
}

async function resend(person: Person) {
  const signal = controller?.signal
  if (
    !client ||
    !session.value ||
    !signal ||
    signal.aborted ||
    sending.value ||
    status.value[person.id] === 'requested'
  )
    return
  sending.value = person.id
  const result = await resendSetup(client, session.value, permissions.value, person, search.value, signal)
  if (!signal.aborted) {
    status.value[person.id] = result
    sending.value = ''
  }
}
</script>

<template>
  <Card class="overflow-hidden p-0">
    <header class="space-y-4 border-b p-5">
      <div class="flex items-center justify-between gap-3">
        <div>
          <h2 class="text-lg font-semibold">{{ accounts ? 'Kontoeinrichtung' : 'Personenverzeichnis' }}</h2>
          <p v-if="!loading && !failure" role="status" class="text-sm text-muted-foreground">
            <span v-if="accounts && total"
              >{{ offset + 1 }}–{{ offset + rows.length }} von {{ total }} Konten</span
            >
            <span v-else>{{ rows.length }} {{ rows.length === 1 ? 'Person' : 'Personen' }}</span>
            <span v-if="rows.length === peopleLimit"
              >· Maximal {{ peopleLimit }} Treffer. Bitte grenze die Suche ein.</span
            >
          </p>
        </div>
        <Button
          size="icon"
          variant="ghost"
          aria-label="Personen aktualisieren"
          :disabled="loading || !!sending"
          @click="load"
        >
          <RefreshCw aria-hidden="true" />
        </Button>
      </div>
      <Button v-if="canManage" variant="outline" type="button" :disabled="!!sending" @click="changeView">
        {{ accounts ? 'Zurück zum Personenverzeichnis' : 'Kontoeinrichtung prüfen' }}
      </Button>
      <SearchField
        v-model="search"
        maxlength="100"
        label="Personen suchen"
        :placeholder="accounts ? 'Name oder Benutzer-ID suchen' : 'Name oder Profiltext suchen'"
        :disabled="!!sending"
      />
      <p v-if="inspect && rows.some((person) => person.readiness)" class="text-xs text-muted-foreground">
        Der Einladungsstatus zeigt, ob die E-Mail-Adresse seit der Einladung bestätigt wurde. Linkklicks
        werden nicht erfasst.
      </p>
    </header>
    <AsyncState v-if="loading" state="loading" />
    <AsyncState v-else-if="failure" :state="failure" @retry="load" />
    <AsyncState v-else-if="!rows.length" state="empty" />
    <ul v-else class="divide-y">
      <li v-for="person in rows" :key="person.id">
        <PeopleRow
          :person="person"
          :inspect="inspect"
          :allowed="canResend(person, actor, permissions)"
          :busy="sending === person.id"
          :blocked="!!sending"
          :status="status[person.id]"
          @resend="resend(person)"
        />
      </li>
    </ul>
    <div
      v-if="accounts && !loading && !failure && (offset || total > accountLimit)"
      class="flex justify-between gap-3 border-t p-4"
    >
      <Button variant="outline" :disabled="!!sending || offset === 0" @click="page(offset - accountLimit)"
        >Zurück</Button
      >
      <Button
        variant="outline"
        :disabled="!!sending || offset + rows.length >= total || offset + accountLimit > 100000"
        @click="page(offset + accountLimit)"
        >Weiter</Button
      >
    </div>
  </Card>
</template>
