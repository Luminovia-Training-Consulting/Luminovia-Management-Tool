import { useRoute } from '#app'
import { computed, onScopeDispose, ref, shallowRef, watch } from 'vue'
import { z } from 'zod'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import { deletionAccess } from '~/lib/entity-removal'
import {
  activationAllowed,
  changeActivation,
  evidenceAllowed,
  type PeopleContext,
} from '~/lib/people-details'
import {
  peopleAccess,
  readAccounts,
  readPeople,
  resendSetup,
  type Person,
  type SendResult,
} from '~/lib/people-directory'
import { canEditRoles } from '~/lib/people-management'
import { readProfileRoles, readTopics } from '~/lib/profile'

/** Manages directory/account search, filtering, pagination, activation, deletion, and invite resend actions. */
export function usePeopleDirectory() {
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
  const topicFilter = ref('')
  const topicOptions = shallowRef<{ id: string; label: string }[]>([])
  const statusFilter = ref<'all' | 'active' | 'blocked'>('all')
  const editing = ref('')
  const roleBusy = ref(false)
  const deletingAccount = shallowRef<Person>()
  const canDeleteAccounts = ref(false)
  const notice = ref('')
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
  const filteredRows = computed(() => {
    if (!accounts.value || statusFilter.value === 'all') return rows.value
    const wantActive = statusFilter.value === 'active'
    return rows.value.filter((row) => row.account?.active === wantActive)
  })
  const blockedCount = computed(() => rows.value.filter((row) => row.account && !row.account.active).length)
  const loading = ref(false)
  const failure = ref<'unavailable' | 'denied'>()
  const sending = ref('')
  const changing = ref('')
  const activationErrors = ref<Record<string, string>>({})
  const blocked = computed(() => !!sending.value || !!changing.value || roleBusy.value)
  const status = ref<Record<string, SendResult>>({})
  let controller: AbortController | undefined
  let probeController: AbortController | undefined
  let probedDeletionKey = ''
  let timer: ReturnType<typeof setTimeout> | undefined

  function resetDeletionProbe() {
    probeController?.abort()
    probeController = undefined
    probedDeletionKey = ''
    canDeleteAccounts.value = false
  }

  function cancel() {
    clearTimeout(timer)
    controller?.abort()
    ctx.value = undefined
    selected.value = ''
    sending.value = ''
    changing.value = ''
    editing.value = ''
    deletingAccount.value = undefined
    roleBusy.value = false
    activationErrors.value = {}
  }

  function probeAccountDeletion(currentCtx: PeopleContext) {
    const hasDeletionRole = currentCtx.roles.some(
      (role) => role === 'admin' || role === 'owner' || role === 'management',
    )
    if (!hasDeletionRole) {
      resetDeletionProbe()
      return
    }
    const probeKey = `${currentCtx.session.user.id}:${currentCtx.roles.join(',')}`
    if (probedDeletionKey === probeKey) return
    probeController?.abort()
    probeController = new AbortController()
    const probeSignal = probeController.signal
    probedDeletionKey = probeKey
    void deletionAccess({ ...currentCtx, signal: probeSignal })
      .then((info) => {
        if (!probeSignal.aborted && probedDeletionKey === probeKey) {
          canDeleteAccounts.value = info.kinds.includes('account')
        }
      })
      .catch(() => {
        if (!probeSignal.aborted && probedDeletionKey === probeKey) {
          canDeleteAccounts.value = false
        }
      })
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
      ctx.value = {
        client,
        session: session.value,
        roles: roles.value,
        permissions: permissions.value,
        signal,
      }
      if (access.value.feedback && !accounts.value) return
      if (accounts.value && canManage.value) {
        const pageData = await readAccounts(client, session.value, search.value, offset.value, signal)
        if (signal.aborted) return
        rows.value = pageData.rows
        total.value = pageData.total
        probeAccountDeletion(ctx.value)
        if (companyId.value && canEditRoles(ctx.value)) editing.value = 'invite'
        if (
          route.query.user === search.value &&
          pageData.rows.length === 1 &&
          pageData.rows[0]?.id === search.value &&
          evidenceAllowed(ctx.value, pageData.rows[0])
        )
          selected.value = search.value
      } else {
        const directory = await readPeople(
          client,
          search.value,
          signal,
          session.value,
          topicFilter.value || null,
        )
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
      resetDeletionProbe()
      notice.value = ''
      statusFilter.value = 'all'
      topicFilter.value = ''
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
  watch(topicFilter, () => {
    if (accounts.value) return
    cancel()
    rows.value = []
    loading.value = true
    void load()
  })
  watch(
    [session, accounts],
    () => {
      topicOptions.value = []
      if (!client || !session.value || accounts.value) return
      const ctrl = new AbortController()
      void readTopics(client, session.value, ctrl.signal)
        .then((items) => {
          if (!ctrl.signal.aborted)
            topicOptions.value = items
              .filter((t) => !t.archived_at)
              .map((t) => ({ id: t.id, label: t.label_de }))
        })
        .catch(() => {})
    },
    { immediate: true },
  )
  watch(search, () => {
    offset.value = 0
    cancel()
    rows.value = []
    loading.value = true
    timer = setTimeout(load, 300)
  })
  onScopeDispose(() => {
    cancel()
    resetDeletionProbe()
  })

  function page(next: number) {
    offset.value = next
    void load()
  }
  function refresh() {
    status.value = Object.fromEntries(
      Object.entries(status.value).filter(([, state]) => state === 'requested'),
    )
    roles.value = undefined
    void load()
  }
  function changeView() {
    accounts.value = !accounts.value
    statusFilter.value = 'all'
    notice.value = ''
    page(0)
  }
  function openBlockedAccounts() {
    accounts.value = true
    statusFilter.value = 'blocked'
    notice.value = ''
    offset.value = 0
    void load()
  }
  function onAccountDeleted() {
    deletingAccount.value = undefined
    notice.value = 'Account endgültig gelöscht.'
    void load()
  }
  async function activate(person: Person) {
    const context = ctx.value
    if (!context || blocked.value || !rows.value.includes(person) || !activationAllowed(context, person))
      return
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

  return {
    actor,
    permissions,
    access,
    inspect,
    ctx,
    selected,
    accounts,
    statusFilter,
    topicFilter,
    topicOptions,
    editing,
    roleBusy,
    deletingAccount,
    canDeleteAccounts,
    notice,
    companyId,
    canManage,
    offset,
    total,
    search,
    rows,
    filteredRows,
    blockedCount,
    loading,
    failure,
    sending,
    activationErrors,
    blocked,
    status,
    load,
    page,
    refresh,
    changeView,
    openBlockedAccounts,
    onAccountDeleted,
    activate,
    resend,
  }
}
