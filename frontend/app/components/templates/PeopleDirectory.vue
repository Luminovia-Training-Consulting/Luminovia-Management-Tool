<script setup lang="ts">
import { computed, onScopeDispose, ref, shallowRef, watch } from 'vue'
import { useRoute } from '#app'
import PeopleFeedback from '~/components/templates/PeopleFeedback.vue'
import LecturerCompensation from '~/components/templates/LecturerCompensation.vue'
import PeopleEvidence from '~/components/templates/PeopleEvidence.vue'
import PeopleRoles from '~/components/templates/PeopleRoles.vue'
import { canEditRoles } from '~/lib/people-management'
import { z } from 'zod'
import { readProfileRoles } from '~/lib/profile'
import { editProfileAllowed, apiAllowed } from '~/lib/managed-account'
import PeopleManaged from '~/components/templates/PeopleManaged.vue'
import TakeoverExemption from '~/components/templates/TakeoverExemption.vue'
import PeopleApi from '~/components/templates/PeopleApi.vue'
import {
  activationAllowed,
  changeActivation,
  evidenceAllowed,
  type PeopleContext,
} from '~/lib/people-details'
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
  peopleAccess,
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
const route = useRoute()
const roles = shallowRef<readonly string[]>()
const access = computed(() => peopleAccess(roles.value ?? [], permissions.value, route.query.lecturers))
const inspect = computed(() => access.value.inspect)
const ctx = shallowRef<PeopleContext>()
const selected = ref('')
const accounts = ref(false)
const editing = ref('')
const roleBusy = ref(false)
const companyId = computed(() =>
  route.query.company === 'new' && permissions.value.includes('organisations.manage')
    ? 'new'
    : z.uuid().safeParse(route.query.company).data,
)
const canManage = computed(() => access.value.accounts)
const offset = ref(0)
const total = ref(0)
const search = ref('')
const rows = shallowRef<Person[]>([])
const loading = ref(false)
const failure = ref<'unavailable' | 'denied'>()
const sending = ref('')
const changing = ref('')
const activationErrors = ref<Record<string, string>>({})
const blocked = computed(() => !!sending.value || !!changing.value || roleBusy.value)
const status = ref<Record<string, SendResult>>({})
let controller: AbortController | undefined
let timer: ReturnType<typeof setTimeout> | undefined

function cancel() {
  clearTimeout(timer)
  controller?.abort()
  ctx.value = undefined
  selected.value = ''
  sending.value = ''
  changing.value = ''
  editing.value = ''
  roleBusy.value = false
  activationErrors.value = {}
}

async function load() {
  cancel()
  controller = new AbortController()
  const { signal } = controller
  loading.value = true
  rows.value = []
  failure.value = undefined
  try {
    if (!client || !actor.value || !session.value) {
      failure.value = 'denied'
      return
    }
    if (!roles.value) {
      const current = await readProfileRoles(client, session.value, signal)
      if (signal.aborted) return
      roles.value = current
      if (!canManage.value) {
        if (route.path === '/admin/accounts') {
          failure.value = 'denied'
          return
        }
        accounts.value = false
      }
    }
    ctx.value = { client, session: session.value, roles: roles.value, permissions: permissions.value, signal }
    if (access.value.feedback && !accounts.value) return
    if (accounts.value && canManage.value) {
      const page = await readAccounts(client, session.value, search.value, offset.value, signal)
      if (signal.aborted) return
      rows.value = page.rows
      total.value = page.total
      if (companyId.value && canEditRoles(ctx.value)) editing.value = 'invite'
      if (
        route.query.user === search.value &&
        page.rows.length === 1 &&
        page.rows[0]?.id === search.value &&
        evidenceAllowed(ctx.value, page.rows[0])
      )
        selected.value = search.value
    } else {
      const directory = await readPeople(client, search.value, signal, session.value)
      if (!signal.aborted) rows.value = directory
    }
  } catch (error) {
    if (!signal.aborted)
      failure.value = (error as { code?: string })?.code === '42501' ? 'denied' : 'unavailable'
  } finally {
    if (!signal.aborted) loading.value = false
  }
}

watch(
  [session, permissions, () => route.fullPath],
  () => {
    roles.value = undefined
    accounts.value =
      route.path === '/admin/accounts' || (route.path === '/admin/people' && !!route.query.user)
    search.value = accounts.value
      ? (z.uuid().safeParse(route.query.user).data?.toLowerCase() ??
        (typeof route.query.q === 'string' ? route.query.q.slice(0, 100) : ''))
      : ''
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
function refresh() {
  status.value = Object.fromEntries(Object.entries(status.value).filter(([, state]) => state === 'requested'))
  roles.value = undefined
  void load()
}

function changeView() {
  accounts.value = !accounts.value
  page(0)
}
async function activate(person: Person) {
  const context = ctx.value
  if (!context || blocked.value || !rows.value.includes(person) || !activationAllowed(context, person)) return
  changing.value = person.id
  selected.value = ''
  try {
    await changeActivation(context, person)
    if (context.signal.aborted) return
    delete status.value[person.id]
    await load()
  } catch (error) {
    if (!context.signal.aborted)
      activationErrors.value[person.id] =
        error instanceof Error && error.message === 'changed'
          ? 'Kontodaten geändert. Bitte aktualisiere die Liste.'
          : 'Änderung nicht bestätigt. Bitte aktualisiere die Liste.'
  } finally {
    if (!context.signal.aborted) changing.value = ''
  }
}

async function resend(person: Person) {
  const signal = controller?.signal
  if (
    !access.value.resend ||
    !client ||
    !session.value ||
    !signal ||
    signal.aborted ||
    blocked.value ||
    !rows.value.includes(person) ||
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
          <h2 class="text-lg font-semibold">
            {{
              accounts
                ? 'Kontoeinrichtung'
                : access.feedback
                  ? 'Dozenten für Unternehmen'
                  : 'Personenverzeichnis'
            }}
          </h2>
          <p
            v-if="!loading && !failure && (accounts || !access.feedback)"
            role="status"
            class="text-sm text-muted-foreground"
          >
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
          :disabled="loading || blocked"
          @click="refresh"
        >
          <RefreshCw aria-hidden="true" />
        </Button>
      </div>
      <Button v-if="canManage" variant="outline" type="button" :disabled="blocked" @click="changeView">
        {{ accounts ? 'Zurück zum Personenverzeichnis' : 'Kontoeinrichtung prüfen' }}
      </Button>
      <Button
        v-if="accounts && ctx && canEditRoles(ctx)"
        variant="outline"
        :disabled="blocked"
        @click="editing = editing === 'invite' ? '' : 'invite'"
        >{{ editing === 'invite' ? 'Einladung schließen' : 'Konto einladen' }}</Button
      >
      <PeopleRoles
        v-if="accounts && ctx && editing === 'invite'"
        :ctx="ctx"
        :company="companyId"
        @busy="roleBusy = $event"
      />
      <Button
        v-if="accounts && ctx && canEditRoles(ctx) && permissions.includes('mail.settings.manage')"
        variant="outline"
        as-child
      >
        <NuxtLink to="/admin/mail?kind=invitation">Zustellung von Einladungen prüfen</NuxtLink>
      </Button>
      <Button v-if="access.company && !accounts && !sending" variant="outline" as-child>
        <NuxtLink :to="access.feedback ? '/people?lecturers=booked' : '/people?lecturers=feedback'">{{
          access.feedback ? 'Gebuchte Lehrkräfte' : 'Lehrkräfte und Bewertungen'
        }}</NuxtLink>
      </Button>
      <SearchField
        v-model="search"
        maxlength="100"
        label="Personen suchen"
        :placeholder="
          accounts
            ? 'Name oder Benutzer-ID suchen'
            : access.feedback
              ? 'Name suchen'
              : 'Name oder Profiltext suchen'
        "
        :disabled="blocked"
      />
      <p v-if="inspect && rows.some((person) => person.readiness)" class="text-xs text-muted-foreground">
        Der Einladungsstatus zeigt, ob die E-Mail-Adresse seit der Einladung bestätigt wurde. Linkklicks
        werden nicht erfasst.
      </p>
    </header>
    <AsyncState v-if="loading" state="loading" />
    <AsyncState v-else-if="failure" :state="failure" @retry="load" />
    <PeopleFeedback v-else-if="ctx && access.feedback && !accounts" :ctx="ctx" :search="search" />
    <AsyncState v-else-if="!rows.length" state="empty" />
    <ul v-else class="divide-y">
      <li v-for="person in rows" :key="person.id">
        <PeopleRow
          :person="person"
          :inspect="inspect"
          :allowed="access.resend && canResend(person, actor, permissions)"
          :details="!!ctx && (!person.account || evidenceAllowed(ctx, person))"
          :expanded="selected === person.id"
          @toggle="selected = selected === person.id ? '' : person.id"
          :busy="sending === person.id"
          :blocked="blocked"
          :activation="!!ctx && activationAllowed(ctx, person)"
          :activation-error="activationErrors[person.id]"
          @activate="activate(person)"
          :status="status[person.id]"
          @resend="resend(person)"
        />
        <div v-if="person.account && ctx" class="flex flex-wrap gap-2 px-5 pb-4">
          <Button
            v-if="editProfileAllowed(ctx, person)"
            variant="outline"
            size="sm"
            :disabled="blocked"
            @click="editing = editing === 'profile-' + person.id ? '' : 'profile-' + person.id"
            >{{ editing === 'profile-' + person.id ? 'Profil schließen' : 'Profil bearbeiten' }}</Button
          >
          <Button
            v-if="apiAllowed(ctx, person)"
            variant="outline"
            size="sm"
            :disabled="blocked"
            @click="editing = editing === 'api-' + person.id ? '' : 'api-' + person.id"
            >{{ editing === 'api-' + person.id ? 'API schließen' : 'API-Zugriff' }}</Button
          >
          <Button
            v-if="canEditRoles(ctx, person)"
            variant="outline"
            size="sm"
            :disabled="blocked"
            @click="editing = editing === person.id ? '' : person.id"
            >{{ editing === person.id ? 'Rollen schließen' : 'Rollen bearbeiten' }}</Button
          >
          <Button
            v-if="
              permissions.includes('contracts.manage') &&
              person.account.roles.some((role) => ['lecturer', 'senior_lecturer'].includes(role))
            "
            variant="outline"
            size="sm"
            as-child
            ><NuxtLink :to="'/admin/contracts?user=' + person.id">Verträge</NuxtLink></Button
          >
        </div>
        <TakeoverExemption v-if="ctx && person.account?.active && ctx.roles.includes('admin') && ctx.permissions.includes('users.manage') && person.account.roles.some(role=>role==='lecturer'||role==='senior_lecturer')" :ctx="ctx" kind="lecturer" :id="person.id"/>
        <PeopleManaged
          v-if="ctx && editing === 'profile-' + person.id"
          :ctx="ctx"
          :person="person"
          @busy="roleBusy = $event"
          @saved="load"
        />
        <PeopleApi
          v-if="ctx && editing === 'api-' + person.id"
          :ctx="ctx"
          :person="person"
          @busy="roleBusy = $event"
        />
        <PeopleRoles
          v-if="ctx && editing === person.id"
          :ctx="ctx"
          :person="person"
          @busy="roleBusy = $event"
          @saved="load"
        />
        <LecturerCompensation v-if="ctx && selected === person.id" :ctx="ctx" :person="person" />
        <PeopleEvidence v-if="ctx && selected === person.id" :ctx="ctx" :person="person" />
      </li>
    </ul>
    <div
      v-if="accounts && !loading && !failure && (offset || total > accountLimit)"
      class="flex justify-between gap-3 border-t p-4"
    >
      <Button variant="outline" :disabled="blocked || offset === 0" @click="page(offset - accountLimit)"
        >Zurück</Button
      >
      <Button
        variant="outline"
        :disabled="blocked || offset + rows.length >= total || offset + accountLimit > 100000"
        @click="page(offset + accountLimit)"
        >Weiter</Button
      >
    </div>
  </Card>
</template>
