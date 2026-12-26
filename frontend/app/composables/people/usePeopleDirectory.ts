import { useRoute } from '#app'
import { computed, onScopeDispose, ref, shallowRef, watch } from 'vue'
import { z } from 'zod'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import { useSelection } from '~/composables/useSelection'
import { deletionAccess } from '~/lib/entity-removal'
import {
  activationAllowed,
  changeActivation,
  evidenceAllowed,
  type PeopleContext,
} from '~/lib/people-details'
import {
  canResend,
  computeAccountFilterCounts,
  matchesAccountFilters,
  peopleAccess,
  readAccounts,
  readAllAccounts,
  readPeople,
  resendSetup,
  type AccountFilters,
  type Person,
  type SendResult,
} from '~/lib/people-directory'
import { canEditRoles, roleChange } from '~/lib/people-management'
import { readProfileRoles, readTopics } from '~/lib/profile'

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
  const allLoaded = ref(false)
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
  const activeFilters = computed<AccountFilters>(() => ({
    status: statusFilter.value,
    role: roleFilter.value,
    confirmation: confirmationFilter.value,
  }))
  const filterCounts = computed(() =>
    accounts.value
      ? computeAccountFilterCounts(rows.value, activeFilters.value)
      : { active: 0, blocked: 0, confirmed: 0, pending: 0, failed: 0, total: rows.value.length },
  )
  const filteredRows = computed(() => {
    if (!accounts.value) return rows.value
    if (!filterActive.value) return rows.value
    return rows.value.filter((row) => matchesAccountFilters(row, activeFilters.value))
  })
  const activeCount = computed(() => filterCounts.value.active)
  const blockedCount = computed(() => filterCounts.value.blocked)
  const confirmedCount = computed(() => filterCounts.value.confirmed)
  const pendingCount = computed(() => filterCounts.value.pending)
  const failedCount = computed(() => filterCounts.value.failed)
  const selection = useSelection()
  const selectedIds = computed(() => selection.selected.value)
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
  let loadController: AbortController | undefined
  let sessionController: AbortController | undefined
  let probeController: AbortController | undefined
  let probedDeletionKey = ''
  let consumedCompanyParam = ''
  let timer: ReturnType<typeof setTimeout> | undefined
  let lastSearch = ''
  let lastTopic = ''
  let lastFilterKey = 'all||all'

  function currentFilterKey() {
    return `${statusFilter.value}|${roleFilter.value}|${confirmationFilter.value}`
  }

  function clearSelection() {
    selection.clear()
  }

  function toggleSelect(id: string, checked: boolean) {
    if (accounts.value && id === actor.value) return
    selection.toggle(id, checked)
  }

  function selectAllVisible() {
    selection.setAll(
      filteredRows.value
        .filter((person) => (accounts.value ? person.id !== actor.value && Boolean(person.account) : true))
        .map((person) => person.id),
    )
  }

  function resetDeletionProbe() {
    probeController?.abort()
    probeController = undefined
    probedDeletionKey = ''
    canDeleteAccounts.value = false
  }

  function ensureSessionController(): AbortController {
    if (!sessionController || sessionController.signal.aborted) {
      sessionController = new AbortController()
    }
    return sessionController
  }

  function resetSessionScope() {
    clearTimeout(timer)
    loadController?.abort()
    loadController = undefined
    sessionController?.abort()
    sessionController = undefined
    ctx.value = undefined
    allLoaded.value = false
    scanCapped.value = false
    selection.clear()
    sending.value = ''
    changing.value = ''
    selected.value = ''
    editing.value = ''
    roleBusy.value = false
    deletingAccount.value = undefined
    bulkBusy.value = false
    activationErrors.value = {}
    status.value = {}
  }

  function cancel(options?: { keepEditing?: boolean; keepStatus?: boolean }) {
    clearTimeout(timer)
    loadController?.abort()
    loadController = undefined
    if (!options?.keepEditing) {
      ctx.value = undefined
      selected.value = ''
      editing.value = ''
      roleBusy.value = false
      deletingAccount.value = undefined
    }
    selection.clear()
    sending.value = ''
    changing.value = ''
    bulkBusy.value = false
    activationErrors.value = {}
    if (!options?.keepStatus) status.value = {}
  }

  async function loadAllAccountsForCsv(): Promise<{ rows: Person[]; capped: boolean }> {
    const signal = loadController?.signal ?? ensureSessionController().signal
    if (!accounts.value || !canManage.value || !client || !session.value) {
      return { rows: filteredRows.value, capped: false }
    }
    if (allLoaded.value || (filterActive.value && !scanCapped.value) || total.value <= rows.value.length) {
      return { rows: filteredRows.value, capped: scanCapped.value }
    }
    const result = await readAllAccounts(client, session.value, search.value, signal)
    return {
      rows: result.rows.filter((row) => matchesAccountFilters(row, activeFilters.value)),
      capped: result.capped,
    }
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

  async function load(options?: {
    keepEditing?: boolean
    keepNotice?: boolean
    keepStatus?: boolean
    keepRows?: boolean
  }) {
    const keepEditing = Boolean(options?.keepEditing)
    const keepStatus = Boolean(options?.keepStatus)
    const keepRows = Boolean(options?.keepRows)
    cancel({ keepEditing, keepStatus })
    if (!options?.keepNotice) {
      notice.value = ''
      noticeTone.value = 'success'
    }
    const requestController = new AbortController()
    loadController = requestController
    const { signal } = requestController
    const activeSession = ensureSessionController()
    loading.value = !keepEditing
    if (!keepEditing && !keepRows) {
      rows.value = []
      allLoaded.value = false
      scanCapped.value = false
    } else if (keepRows) {
      allLoaded.value = false
      scanCapped.value = false
    }
    failure.value = undefined
    try {
      if (!client || !actor.value || !session.value) {
        rows.value = []
        failure.value = 'denied'
        return
      }
      if (!roles.value) {
        const current = await readProfileRoles(client, session.value, signal)
        if (signal.aborted) return
        roles.value = current
        if (!canManage.value) {
          if (route.path === '/admin/accounts') {
            rows.value = []
            failure.value = 'denied'
            return
          }
          accounts.value = false
        }
      }
      const nextCtx: PeopleContext = {
        client,
        session: session.value,
        roles: roles.value,
        permissions: permissions.value,
        signal: activeSession.signal,
      }
      if (!keepEditing || !ctx.value || ctx.value.session.user.id !== nextCtx.session.user.id) {
        ctx.value = nextCtx
      }
      if (access.value.feedback && !accounts.value) return
      if (accounts.value && canManage.value) {
        if (offset.value > 0 && !allLoaded.value && !filterActive.value) {
          const pageData = await readAccounts(client, session.value, search.value, offset.value, signal)
          if (signal.aborted) return
          rows.value = pageData.rows
          total.value = pageData.total
          allLoaded.value = pageData.rows.length >= pageData.total
          scanCapped.value = false
        } else {
          const batched = await readAllAccounts(client, session.value, search.value, signal)
          if (signal.aborted) return
          rows.value = batched.rows
          total.value = batched.total
          scanCapped.value = batched.capped
          allLoaded.value = !batched.capped && batched.rows.length >= batched.total
          if (
            route.query.user === search.value &&
            batched.rows.length === 1 &&
            batched.rows[0]?.id === search.value &&
            ctx.value &&
            evidenceAllowed(ctx.value, batched.rows[0])
          )
            selected.value = search.value
        }
        if (ctx.value) probeAccountDeletion(ctx.value)
        if (
          companyId.value &&
          companyId.value !== consumedCompanyParam &&
          ctx.value &&
          canEditRoles(ctx.value)
        ) {
          consumedCompanyParam = companyId.value
          editing.value = 'invite'
        }
      } else {
        if (ctx.value) probeAccountDeletion(ctx.value)
        const directory = await readPeople(
          client,
          search.value,
          signal,
          session.value,
          topicFilter.value || null,
        )
        if (!signal.aborted) {
          rows.value = directory
          allLoaded.value = true
          total.value = directory.length
        }
      }
    } catch (error) {
      if (!signal.aborted) {
        const nextFailure = (error as { code?: string })?.code === '42501' ? 'denied' : 'unavailable'
        if (nextFailure === 'denied') rows.value = []
        failure.value = nextFailure
      }
    } finally {
      if (!signal.aborted) loading.value = false
    }
  }

  watch(
    [() => session.value?.user.id, () => permissions.value.join(','), () => route.fullPath],
    () => {
      resetSessionScope()
      roles.value = undefined
      resetDeletionProbe()
      notice.value = ''
      noticeTone.value = 'success'
      bulkNotice.value = ''
      bulkError.value = ''
      statusFilter.value = 'all'
      roleFilter.value = ''
      confirmationFilter.value = 'all'
      lastFilterKey = 'all||all'
      topicFilter.value = ''
      lastTopic = ''
      if (!route.query.company) consumedCompanyParam = ''
      accounts.value =
        route.path === '/admin/accounts' || (route.path === '/admin/people' && !!route.query.user)
      const nextSearch = accounts.value
        ? (z.uuid().safeParse(route.query.user).data?.toLowerCase() ??
          (typeof route.query.q === 'string' ? route.query.q.slice(0, 100) : ''))
        : ''
      lastSearch = nextSearch
      search.value = nextSearch
      offset.value = 0
      void load()
    },
    { immediate: true, flush: 'sync' },
  )
  watch(topicFilter, (next) => {
    if (next === lastTopic) return
    lastTopic = next
    if (accounts.value) return
    cancel()
    rows.value = []
    loading.value = true
    void load()
  })
  watch([statusFilter, roleFilter, confirmationFilter], () => {
    const nextKey = currentFilterKey()
    if (nextKey === lastFilterKey) return
    lastFilterKey = nextKey
    selection.clear()
    offset.value = 0
    if (accounts.value && !allLoaded.value) void load({ keepNotice: true, keepStatus: true })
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
  watch(search, (next) => {
    if (next === lastSearch) return
    lastSearch = next
    offset.value = 0
    allLoaded.value = false
    cancel({ keepStatus: true })
    if (!rows.value.length) loading.value = true
    timer = setTimeout(() => void load({ keepRows: true }), 300)
  })
  onScopeDispose(() => {
    resetSessionScope()
    resetDeletionProbe()
  })

  function page(next: number) {
    offset.value = Math.max(0, next)
    if (accounts.value && allLoaded.value) {
      selection.clear()
      return
    }
    void load({ keepStatus: true })
  }
  function refresh() {
    status.value = Object.fromEntries(
      Object.entries(status.value).filter(([, state]) => state === 'requested'),
    )
    activationErrors.value = {}
    bulkNotice.value = ''
    bulkError.value = ''
    roles.value = undefined
    allLoaded.value = false
    offset.value = 0
    void load({ keepStatus: true })
  }
  function resetFilters() {
    selection.clear()
    offset.value = 0
    if (accounts.value) {
      const changed =
        statusFilter.value !== 'all' || roleFilter.value !== '' || confirmationFilter.value !== 'all'
      statusFilter.value = 'all'
      roleFilter.value = ''
      confirmationFilter.value = 'all'
      lastFilterKey = 'all||all'
      if (changed && !allLoaded.value) void load({ keepNotice: true, keepStatus: true })
      return
    }
    if (topicFilter.value !== '') {
      topicFilter.value = ''
    }
  }
  function changeView() {
    accounts.value = !accounts.value
    statusFilter.value = 'all'
    roleFilter.value = ''
    confirmationFilter.value = 'all'
    lastFilterKey = 'all||all'
    notice.value = ''
    noticeTone.value = 'success'
    bulkNotice.value = ''
    bulkError.value = ''
    selection.clear()
    allLoaded.value = false
    offset.value = 0
    void load({ keepStatus: true })
  }
  function openBlockedAccounts() {
    accounts.value = true
    statusFilter.value = 'blocked'
    roleFilter.value = ''
    confirmationFilter.value = 'all'
    lastFilterKey = 'blocked||all'
    notice.value = ''
    noticeTone.value = 'success'
    bulkNotice.value = ''
    bulkError.value = ''
    selection.clear()
    allLoaded.value = false
    rows.value = []
    offset.value = 0
    void load()
  }
  function onAccountDeleted() {
    deletingAccount.value = undefined
    noticeTone.value = 'success'
    notice.value = 'Account endgültig gelöscht.'
    allLoaded.value = false
    offset.value = 0
    void load({ keepNotice: true })
  }
  function onSavedNotice(msg?: string, tone: 'success' | 'warning' = 'success') {
    if (msg) {
      notice.value = msg
      noticeTone.value = tone
    }
    allLoaded.value = false
    offset.value = 0
    void load({ keepEditing: true, keepNotice: true, keepStatus: true })
  }
  async function activate(person: Person) {
    const context = ctx.value
    if (!context || blocked.value || !rows.value.includes(person) || !activationAllowed(context, person))
      return
    changing.value = person.id
    selected.value = ''
    if (activationErrors.value[person.id]) {
      const nextErrors = { ...activationErrors.value }
      delete nextErrors[person.id]
      activationErrors.value = nextErrors
    }
    try {
      await changeActivation(context, person)
      if (context.signal.aborted) return
      delete status.value[person.id]
      allLoaded.value = false
      offset.value = 0
      await load({ keepNotice: true, keepStatus: true })
    } catch (error) {
      if (!context.signal.aborted)
        activationErrors.value = {
          ...activationErrors.value,
          [person.id]:
            error instanceof Error && error.message === 'changed'
              ? 'Kontodaten geändert. Bitte aktualisiere die Liste.'
              : 'Änderung nicht bestätigt. Bitte aktualisiere die Liste.',
        }
    } finally {
      if (!context.signal.aborted && changing.value === person.id) changing.value = ''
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
      allLoaded.value = false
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
      allLoaded.value = false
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
    const activeSession = ensureSessionController()
    const signal = activeSession.signal
    if (!access.value.resend || !client || !session.value || signal.aborted || blocked.value) return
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
          accounts.value ? null : topicFilter.value || null,
        )
        if (signal.aborted) return
        status.value = { ...status.value, [person.id]: result }
        if (result === 'requested') requested++
        else failed++
      }
      if (requested) bulkNotice.value = `${requested} Bestätigungsmail(s) erneut angefordert.`
      if (failed) bulkError.value = `${failed} Versandversuch(e) konnten nicht bestätigt werden.`
      selection.clear()
      if (requested) {
        allLoaded.value = false
        await load({ keepEditing: true, keepNotice: true, keepStatus: true })
      }
    } finally {
      if (!signal.aborted) bulkBusy.value = false
    }
  }
  async function resend(person: Person) {
    const activeSession = ensureSessionController()
    const signal = activeSession.signal
    if (
      !access.value.resend ||
      !client ||
      !session.value ||
      signal.aborted ||
      blocked.value ||
      !rows.value.includes(person) ||
      status.value[person.id] === 'requested'
    )
      return
    sending.value = person.id
    const result = await resendSetup(
      client,
      session.value,
      permissions.value,
      person,
      search.value,
      signal,
      accounts.value ? null : topicFilter.value || null,
    )
    if (!signal.aborted) {
      status.value = { ...status.value, [person.id]: result }
      if (sending.value === person.id) sending.value = ''
      if (result === 'requested') {
        allLoaded.value = false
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
    allLoaded,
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
    activeCount,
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
    resetFilters,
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
