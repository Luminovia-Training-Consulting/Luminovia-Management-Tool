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
  canResend,
  peopleAccess,
  readAccounts,
  readPeople,
  resendSetup,
  type Person,
  type SendResult,
} from '~/lib/people-directory'
import { canEditRoles, roleChange } from '~/lib/people-management'
import { readProfileRoles, readTopics } from '~/lib/profile'
import { assertCurrent } from '~/lib/portal-setup'

const FILTER_BATCH_LIMIT = 100
const FILTER_SAFETY_CAP = 1000

const batchAccountSchema = z.object({
  id: z.uuid(),
  luminovia_user_id: z.string().nullable(),
  display_name: z.string(),
  roles: z.array(z.string()),
  active: z.boolean(),
  can_assign_roles: z.boolean(),
  can_change_active: z.boolean().optional(),
  can_resend_setup: z.boolean().optional(),
  email: z.string().nullish(),
  email_confirmed_at: z.string().nullish(),
  last_sign_in_at: z.string().nullish(),
  invite_status: z.string().nullish(),
  invite_sent_at: z.string().nullish(),
})

const batchAccountPageSchema = z.object({
  items: z.array(batchAccountSchema).max(FILTER_BATCH_LIMIT),
  total: z.number().int().nonnegative(),
  offset: z.number().int().nonnegative(),
  limit: z.number().int().min(1).max(FILTER_BATCH_LIMIT),
})

/** Manages directory/account search, filtering, pagination, activation, deletion, bulk roles, and invite resend actions. */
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
  const roleFilter = ref('')
  const confirmationFilter = ref<'all' | 'confirmed' | 'pending' | 'failed'>('all')
  const editing = ref('')
  const roleBusy = ref(false)
  const deletingAccount = shallowRef<Person>()
  const canDeleteAccounts = ref(false)
  const notice = ref('')
  const noticeTone = ref<'success' | 'warning'>('success')
  const scanCapped = ref(false)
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
  const filterActive = computed(
    () =>
      accounts.value &&
      (statusFilter.value !== 'all' || confirmationFilter.value !== 'all' || roleFilter.value !== ''),
  )
  const statusScopedRows = computed(() => {
    if (!accounts.value) return rows.value
    let items = rows.value
    if (statusFilter.value !== 'all') {
      const wantActive = statusFilter.value === 'active'
      items = items.filter((row) => row.account?.active === wantActive)
    }
    if (roleFilter.value) {
      const wanted = roleFilter.value
      items = items.filter((row) => row.account?.roles.includes(wanted))
    }
    return items
  })
  const confirmedCount = computed(
    () => statusScopedRows.value.filter((row) => Boolean(row.account?.email_confirmed_at)).length,
  )
  const failedCount = computed(
    () =>
      statusScopedRows.value.filter(
        (row) => !row.account?.email_confirmed_at && row.account?.invite_status === 'failed',
      ).length,
  )
  const pendingCount = computed(
    () =>
      statusScopedRows.value.filter(
        (row) => !row.account?.email_confirmed_at && row.account?.invite_status !== 'failed',
      ).length,
  )
  const filteredRows = computed(() => {
    if (!accounts.value || confirmationFilter.value === 'all') return statusScopedRows.value
    return statusScopedRows.value.filter((row) => {
      const confirmed = Boolean(row.account?.email_confirmed_at)
      if (confirmationFilter.value === 'confirmed') return confirmed
      if (confirmationFilter.value === 'failed') return !confirmed && row.account?.invite_status === 'failed'
      return !confirmed && row.account?.invite_status !== 'failed'
    })
  })
  const blockedCount = computed(() => rows.value.filter((row) => row.account && !row.account.active).length)
  const selectedIds = shallowRef<string[]>([])
  const bulkBusy = ref(false)
  const bulkNotice = ref('')
  const bulkError = ref('')
  const loading = ref(false)
  const failure = ref<'unavailable' | 'denied'>()
  const sending = ref('')
  const changing = ref('')
  const activationErrors = ref<Record<string, string>>({})
  const blocked = computed(() => !!sending.value || !!changing.value || roleBusy.value || bulkBusy.value)
  const status = ref<Record<string, SendResult>>({})
  let controller: AbortController | undefined
  let probeController: AbortController | undefined
  let probedDeletionKey = ''
  let consumedCompanyParam = ''
  let timer: ReturnType<typeof setTimeout> | undefined

  function clearSelection() {
    selectedIds.value = []
  }

  function toggleSelect(id: string, checked: boolean) {
    if (accounts.value && id === actor.value) return
    if (checked) {
      if (!selectedIds.value.includes(id)) selectedIds.value = [...selectedIds.value, id]
    } else {
      selectedIds.value = selectedIds.value.filter((item) => item !== id)
    }
  }

  function selectAllVisible() {
    selectedIds.value = filteredRows.value
      .filter((person) => (accounts.value ? person.id !== actor.value && Boolean(person.account) : true))
      .map((person) => person.id)
  }

  function resetDeletionProbe() {
    probeController?.abort()
    probeController = undefined
    probedDeletionKey = ''
    canDeleteAccounts.value = false
  }

  function cancel(options?: { keepEditing?: boolean; keepStatus?: boolean }) {
    clearTimeout(timer)
    controller?.abort()
    ctx.value = undefined
    selectedIds.value = []
    sending.value = ''
    changing.value = ''
    if (!options?.keepEditing) {
      selected.value = ''
      editing.value = ''
      roleBusy.value = false
    }
    deletingAccount.value = undefined
    bulkBusy.value = false
    activationErrors.value = {}
    if (!options?.keepStatus) status.value = {}
  }

  async function fetchBatchedAccounts(searchTerm: string, signal: AbortSignal) {
    if (!client || !session.value) throw new Error('denied')
    await assertCurrent(client, session.value)
    signal.throwIfAborted()
    const collected: Person[] = []
    const seen = new Set<string>()
    let cursor = 0
    let knownTotal = Infinity
    let capped = false
    while (cursor < knownTotal && collected.length < FILTER_SAFETY_CAP) {
      const { data, error } = await client.functions.invoke(
        'accounts/v1/users?q=' +
          encodeURIComponent(searchTerm.trim()) +
          '&limit=' +
          FILTER_BATCH_LIMIT +
          '&offset=' +
          cursor,
        {
          method: 'GET',
          signal,
          headers: { Authorization: 'Bearer ' + session.value.access_token },
        },
      )
      signal.throwIfAborted()
      if (error) throw error
      const parsed = batchAccountPageSchema.parse(data)
      if (parsed.offset !== cursor) throw new Error('invalid_account_page')
      knownTotal = parsed.total
      for (const item of parsed.items) {
        if (seen.has(item.id)) continue
        seen.add(item.id)
        collected.push({
          id: item.id,
          display_name: item.display_name,
          luminovia_user_id: item.luminovia_user_id,
          country: '',
          bio_de: null,
          bio_en: null,
          account: { ...item },
        })
      }
      cursor += parsed.items.length
      if (parsed.items.length < FILTER_BATCH_LIMIT) break
    }
    if (cursor < knownTotal) capped = true
    return { rows: collected, total: Number.isFinite(knownTotal) ? knownTotal : collected.length, capped }
  }

  async function loadAllAccountsForCsv(): Promise<{ rows: Person[]; capped: boolean }> {
    const signal = controller?.signal
    if (!accounts.value || !canManage.value || !signal) {
      return { rows: filteredRows.value, capped: false }
    }
    if (filterActive.value || total.value <= rows.value.length) {
      return { rows: filteredRows.value, capped: scanCapped.value }
    }
    const result = await fetchBatchedAccounts(search.value, signal)
    let items = result.rows
    if (statusFilter.value !== 'all') {
      const wantActive = statusFilter.value === 'active'
      items = items.filter((row) => row.account?.active === wantActive)
    }
    if (roleFilter.value) {
      const wanted = roleFilter.value
      items = items.filter((row) => row.account?.roles.includes(wanted))
    }
    if (confirmationFilter.value !== 'all') {
      items = items.filter((row) => {
        const confirmed = Boolean(row.account?.email_confirmed_at)
        if (confirmationFilter.value === 'confirmed') return confirmed
        if (confirmationFilter.value === 'failed')
          return !confirmed && row.account?.invite_status === 'failed'
        return !confirmed && row.account?.invite_status !== 'failed'
      })
    }
    return { rows: items, capped: result.capped }
  }

  function probeAccountDeletion(currentCtx: PeopleContext) {
    const hasRoleManage = currentCtx.permissions.includes('users.roles.manage')
    const hasDeletionRole =
      accounts.value &&
      currentCtx.roles.some((role) => role === 'admin' || role === 'owner' || role === 'management')
    if (!hasRoleManage && !hasDeletionRole) {
      resetDeletionProbe()
      return
    }
    const probeKey = `${currentCtx.session.user.id}:${hasRoleManage}:${currentCtx.roles.join(',')}`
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

  async function load(options?: { keepEditing?: boolean; keepNotice?: boolean; keepStatus?: boolean }) {
    const keepEditing = Boolean(options?.keepEditing)
    const keepStatus = Boolean(options?.keepStatus)
    cancel({ keepEditing, keepStatus })
    if (!options?.keepNotice) {
      notice.value = ''
      noticeTone.value = 'success'
    }
    controller = new AbortController()
    const { signal } = controller
    loading.value = !keepEditing
    if (!keepEditing) rows.value = []
    scanCapped.value = false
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
        if (filterActive.value) {
          const batched = await fetchBatchedAccounts(search.value, signal)
          if (signal.aborted) return
          rows.value = batched.rows
          total.value = batched.total
          scanCapped.value = batched.capped
        } else {
          const pageData = await readAccounts(client, session.value, search.value, offset.value, signal)
          if (signal.aborted) return
          rows.value = pageData.rows
          total.value = pageData.total
          if (
            route.query.user === search.value &&
            pageData.rows.length === 1 &&
            pageData.rows[0]?.id === search.value &&
            evidenceAllowed(ctx.value, pageData.rows[0])
          )
            selected.value = search.value
        }
        probeAccountDeletion(ctx.value)
        if (companyId.value && companyId.value !== consumedCompanyParam && canEditRoles(ctx.value)) {
          consumedCompanyParam = companyId.value
          editing.value = 'invite'
        }
      } else {
        probeAccountDeletion(ctx.value)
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
    [() => session.value?.user.id, () => permissions.value.join(','), () => route.fullPath],
    () => {
      roles.value = undefined
      resetDeletionProbe()
      notice.value = ''
      noticeTone.value = 'success'
      bulkNotice.value = ''
      bulkError.value = ''
      selectedIds.value = []
      statusFilter.value = 'all'
      roleFilter.value = ''
      confirmationFilter.value = 'all'
      topicFilter.value = ''
      if (!route.query.company) consumedCompanyParam = ''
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
  watch([statusFilter, roleFilter, confirmationFilter], () => {
    selectedIds.value = []
    offset.value = 0
    if (accounts.value) void load({ keepNotice: true, keepStatus: true })
  })
  watch(
    [() => session.value?.user.id, accounts],
    (_, __, cleanup) => {
      topicOptions.value = []
      if (!client || !session.value || accounts.value) return
      const ctrl = new AbortController()
      cleanup(() => ctrl.abort())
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
    cancel({ keepStatus: true })
    rows.value = []
    loading.value = true
    timer = setTimeout(() => void load(), 300)
  })
  onScopeDispose(() => {
    cancel()
    resetDeletionProbe()
  })

  function page(next: number) {
    offset.value = next
    void load({ keepStatus: true })
  }
  function refresh() {
    status.value = Object.fromEntries(
      Object.entries(status.value).filter(([, state]) => state === 'requested'),
    )
    bulkNotice.value = ''
    bulkError.value = ''
    roles.value = undefined
    void load({ keepStatus: true })
  }
  function changeView() {
    accounts.value = !accounts.value
    statusFilter.value = 'all'
    roleFilter.value = ''
    confirmationFilter.value = 'all'
    notice.value = ''
    noticeTone.value = 'success'
    bulkNotice.value = ''
    bulkError.value = ''
    selectedIds.value = []
    page(0)
  }
  function openBlockedAccounts() {
    accounts.value = true
    statusFilter.value = 'blocked'
    roleFilter.value = ''
    confirmationFilter.value = 'all'
    notice.value = ''
    noticeTone.value = 'success'
    bulkNotice.value = ''
    bulkError.value = ''
    selectedIds.value = []
    offset.value = 0
  }
  function onAccountDeleted() {
    deletingAccount.value = undefined
    noticeTone.value = 'success'
    notice.value = 'Account endgültig gelöscht.'
    void load({ keepNotice: true })
  }
  function onSavedNotice(msg?: string, tone: 'success' | 'warning' = 'success') {
    if (msg) {
      notice.value = msg
      noticeTone.value = tone
    }
    void load({ keepEditing: true, keepNotice: true, keepStatus: true })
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
      await load({ keepNotice: true, keepStatus: true })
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
  async function bulkChangeActivation(targetActive: boolean) {
    const context = ctx.value
    if (!context || blocked.value || !accounts.value || !selectedIds.value.length) return
    const idSet = new Set(selectedIds.value)
    const targets = filteredRows.value.filter(
      (person) =>
        idSet.has(person.id) &&
        person.id !== actor.value &&
        person.account &&
        person.account.active !== targetActive &&
        activationAllowed(context, person),
    )
    if (!targets.length) {
      bulkNotice.value = ''
      bulkError.value = targetActive
        ? 'Keine auswählbaren gesperrten Konten markiert.'
        : 'Keine auswählbaren aktiven Konten markiert.'
      return
    }
    bulkBusy.value = true
    bulkNotice.value = ''
    bulkError.value = ''
    let succeeded = 0
    let failed = 0
    try {
      for (const person of targets) {
        if (context.signal.aborted) return
        try {
          await changeActivation(context, person)
          delete status.value[person.id]
          succeeded++
        } catch {
          failed++
        }
      }
      if (context.signal.aborted) return
      await load({ keepNotice: true, keepStatus: true })
      if (succeeded) {
        bulkNotice.value = targetActive
          ? `${succeeded} Konto/Konten aktiviert.`
          : `${succeeded} Konto/Konten deaktiviert.`
      }
      if (failed) {
        bulkError.value = `${failed} Änderung(en) konnten nicht bestätigt werden. Bitte prüfe den aktuellen Stand.`
      }
    } finally {
      if (!context.signal.aborted) bulkBusy.value = false
    }
  }
  async function bulkAssignRole(role: string, mode: 'add' | 'replace', organisationId = '') {
    const context = ctx.value
    if (!context || blocked.value || !accounts.value || !selectedIds.value.length || !role) return
    const idSet = new Set(selectedIds.value)
    const targets = filteredRows.value.filter(
      (person) =>
        idSet.has(person.id) &&
        person.id !== actor.value &&
        person.account &&
        person.account.can_assign_roles,
    )
    if (!targets.length) {
      bulkNotice.value = ''
      bulkError.value = 'Keine auswählbaren Konten für Rollenänderungen markiert.'
      return
    }
    bulkBusy.value = true
    bulkNotice.value = ''
    bulkError.value = ''
    let succeeded = 0
    let skipped = 0
    let failed = 0
    try {
      for (const person of targets) {
        if (context.signal.aborted) return
        const currentRoles = person.account!.roles
        const nextRoles =
          mode === 'replace' ? [role] : currentRoles.includes(role) ? currentRoles : [...currentRoles, role]
        if (JSON.stringify([...nextRoles].sort()) === JSON.stringify([...currentRoles].sort())) {
          skipped++
          continue
        }
        try {
          await roleChange(context, person, nextRoles, organisationId)
          succeeded++
        } catch {
          failed++
        }
      }
      if (context.signal.aborted) return
      await load({ keepNotice: true, keepStatus: true })
      if (succeeded) {
        const suffix = skipped ? ` (${skipped} unverändert)` : ''
        bulkNotice.value = `Rollen für ${succeeded} Konto/Konten aktualisiert${suffix}.`
      } else if (skipped && !failed) {
        bulkNotice.value = `${skipped} Konto/Konten hatten diese Rolle bereits.`
      }
      if (failed) {
        bulkError.value = `${failed} Rollenänderung(en) fehlgeschlagen.`
      }
    } finally {
      if (!context.signal.aborted) bulkBusy.value = false
    }
  }
  async function bulkResendSetup() {
    const signal = controller?.signal
    if (!access.value.resend || !client || !session.value || !signal || signal.aborted || blocked.value)
      return
    const idSet = new Set(selectedIds.value)
    const targets = filteredRows.value.filter(
      (person) =>
        idSet.has(person.id) &&
        person.id !== actor.value &&
        canResend(person, actor.value, permissions.value) &&
        status.value[person.id] !== 'requested',
    )
    if (!targets.length) {
      bulkNotice.value = ''
      bulkError.value = 'Für die ausgewählten Konten ist kein erneuter Einrichtungsversand möglich.'
      return
    }
    bulkBusy.value = true
    bulkNotice.value = ''
    bulkError.value = ''
    let requested = 0
    let failed = 0
    try {
      for (const person of targets) {
        if (signal.aborted) return
        const result = await resendSetup(
          client,
          session.value,
          permissions.value,
          person,
          search.value,
          signal,
        )
        if (signal.aborted) return
        status.value[person.id] = result
        if (result === 'requested') requested++
        else failed++
      }
      if (requested) bulkNotice.value = `${requested} Bestätigungsmail(s) erneut angefordert.`
      if (failed) bulkError.value = `${failed} Versandversuch(e) konnten nicht bestätigt werden.`
      selectedIds.value = []
      if (requested) {
        await load({ keepEditing: true, keepNotice: true, keepStatus: true })
      }
    } finally {
      if (!signal.aborted) bulkBusy.value = false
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
      if (result === 'requested') {
        await load({ keepEditing: true, keepNotice: true, keepStatus: true })
      }
    }
  }

  return {
    actor,
    permissions,
    access,
    inspect,
    ctx,
    selected,
    selectedIds,
    accounts,
    statusFilter,
    roleFilter,
    confirmationFilter,
    filterActive,
    scanCapped,
    topicFilter,
    topicOptions,
    editing,
    roleBusy,
    deletingAccount,
    canDeleteAccounts,
    notice,
    noticeTone,
    bulkBusy,
    bulkNotice,
    bulkError,
    companyId,
    canManage,
    offset,
    total,
    search,
    rows,
    filteredRows,
    blockedCount,
    confirmedCount,
    pendingCount,
    failedCount,
    loading,
    failure,
    sending,
    activationErrors,
    blocked,
    status,
    load,
    loadAllAccountsForCsv,
    page,
    refresh,
    changeView,
    openBlockedAccounts,
    onAccountDeleted,
    onSavedNotice,
    activate,
    resend,
    toggleSelect,
    selectAllVisible,
    clearSelection,
    bulkChangeActivation,
    bulkAssignRole,
    bulkResendSetup,
  }
}
