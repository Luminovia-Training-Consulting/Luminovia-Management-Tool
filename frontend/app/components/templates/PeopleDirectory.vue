<script setup lang="ts">
import { useRoute } from '#app'
import { computed, onScopeDispose, ref, shallowRef, watch } from 'vue'
import { z } from 'zod'
import AsyncState from '~/components/molecules/AsyncState.vue'
import PeoplePagination from '~/components/molecules/PeoplePagination.vue'
import PeopleDirectoryHeader from '~/components/organisms/PeopleDirectoryHeader.vue'
import PeopleFeedback from '~/components/templates/PeopleFeedback.vue'
import PeopleResultsList from '~/components/templates/PeopleResultsList.vue'
import PeopleRoles from '~/components/templates/PeopleRoles.vue'
import Card from '~/components/ui/Card.vue'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import {
  activationAllowed,
  changeActivation,
  evidenceAllowed,
  type PeopleContext,
} from '~/lib/people-details'
import {
  accountLimit,
  peopleAccess,
  peopleLimit,
  readAccounts,
  readPeople,
  resendSetup,
  type Person,
  type SendResult,
} from '~/lib/people-directory'
import { canEditRoles } from '~/lib/people-management'
import { readProfileRoles } from '~/lib/profile'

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
      const pageData = await readAccounts(client, session.value, search.value, offset.value, signal)
      if (signal.aborted) return
      rows.value = pageData.rows
      total.value = pageData.total
      if (companyId.value && canEditRoles(ctx.value)) editing.value = 'invite'
      if (
        route.query.user === search.value &&
        pageData.rows.length === 1 &&
        pageData.rows[0]?.id === search.value &&
        evidenceAllowed(ctx.value, pageData.rows[0])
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
    <PeopleDirectoryHeader
      v-model:search="search"
      :accounts="accounts"
      :feedback="access.feedback"
      :loading="loading"
      :failure="!!failure"
      :offset="offset"
      :row-count="rows.length"
      :total="total"
      :people-limit="peopleLimit"
      :blocked="blocked"
      :can-manage="canManage"
      :can-invite="accounts && !!ctx && canEditRoles(ctx)"
      :invite-open="editing === 'invite'"
      :show-mail-check="
        accounts && !!ctx && canEditRoles(ctx) && permissions.includes('mail.settings.manage')
      "
      :show-company-link="access.company && !accounts && !sending"
      :inspect="inspect"
      :has-readiness="rows.some((person) => person.readiness)"
      @refresh="refresh"
      @change-view="changeView"
      @toggle-invite="editing = editing === 'invite' ? '' : 'invite'"
    >
      <template #invite>
        <PeopleRoles
          v-if="accounts && ctx && editing === 'invite'"
          :ctx="ctx"
          :company="companyId"
          @busy="roleBusy = $event"
        />
      </template>
    </PeopleDirectoryHeader>
    <AsyncState v-if="loading" state="loading" />
    <AsyncState v-else-if="failure" :state="failure" @retry="load" />
    <PeopleFeedback v-else-if="ctx && access.feedback && !accounts" :ctx="ctx" :search="search" />
    <AsyncState v-else-if="!rows.length" state="empty" />
    <PeopleResultsList
      v-else
      :rows="rows"
      :ctx="ctx"
      :inspect="inspect"
      :can-resend-allowed="access.resend"
      :actor="actor"
      :permissions="permissions"
      :selected="selected"
      :editing="editing"
      :sending="sending"
      :blocked="blocked"
      :activation-errors="activationErrors"
      :status="status"
      @toggle="selected = $event"
      @activate="activate"
      @resend="resend"
      @toggle-edit="editing = $event"
      @busy="roleBusy = $event"
      @saved="load"
    />
    <PeoplePagination
      v-if="accounts && !loading && !failure && (offset || total > accountLimit)"
      :offset="offset"
      :row-count="rows.length"
      :total="total"
      :account-limit="accountLimit"
      :disabled="blocked"
      @page="page"
    />
  </Card>
</template>
