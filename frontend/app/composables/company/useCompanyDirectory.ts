import { computed, ref, shallowRef, watch } from 'vue'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import {
  companyAccess,
  companyFailure,
  companyLimit,
  companySetup,
  readCompanies,
  readCompanyContacts,
  readCompanyEmployees,
  rosterAccess,
  type Company,
  type CompanyContact,
  type CompanyContext,
  type CompanyEmployee,
  type CompanySetup,
} from '~/lib/company-directory'
import { z } from 'zod'
import { deletionAccess } from '~/lib/entity-removal'
import { companyPayload, freshFields } from '~/lib/company-edits'
import { deCollator } from '~/lib/format-cache'
import { readAccounts, type AccountStatusMeta } from '~/lib/people-directory'
import { invalidatePortalQueries } from '~/lib/query-client'
import { scopedRpc } from '~/lib/scoped-rpc'

function pager<T>() {
  const rows = shallowRef<T[]>([])
  const loading = ref(false)
  const failure = ref<'unavailable' | 'denied'>()
  const more = ref(false)
  let generation = 0
  function clear() {
    generation++
    rows.value = []
    failure.value = undefined
    loading.value = more.value = false
  }
  async function load(ctx: CompanyContext, request: () => Promise<{ items: T[]; has_more: boolean }>) {
    if (loading.value || ctx.signal.aborted) return
    const current = generation
    loading.value = true
    failure.value = undefined
    try {
      const pageData = await request()
      if (ctx.signal.aborted || current !== generation) return
      rows.value = [...rows.value, ...pageData.items]
      more.value = pageData.has_more
    } catch (error) {
      if (ctx.signal.aborted || current !== generation) return
      failure.value = companyFailure(error)
      if (failure.value === 'denied') {
        rows.value = []
        more.value = false
      }
    } finally {
      if (!ctx.signal.aborted && current === generation) loading.value = false
    }
  }
  const props = computed(() => ({
    rows: rows.value,
    loading: loading.value,
    more: more.value,
    failure: failure.value,
  }))
  return { rows, props, load, clear }
}

/** Manages company directory pagination, contacts, employees, inspector editing, blocking, and setup invites. */
export function useCompanyDirectory() {
  const client = usePortal()
  const { session, permissions } = usePortalAuth()
  const search = ref('')
  const statusFilter = ref<'all' | 'active' | 'blocked'>('all')
  const selected = shallowRef<Company>()
  const create = ref(false)
  const edit = ref(false)
  const contact = shallowRef<CompanyContact | null>()
  const notice = ref('')
  const blocking = ref(false)
  const blockError = ref('')
  const selectedIds = shallowRef<string[]>([])
  const bulkBusy = ref(false)
  const dispatchTick = ref(0)
  const canView = computed(() => !!client && !!session.value && companyAccess(permissions.value))
  const canViewMembers = computed(() => canView.value && rosterAccess(permissions.value))
  const canDeleteCompanies = ref(false)
  const states = ref<Record<string, CompanySetup>>({})
  const memberMeta = ref<Record<string, AccountStatusMeta>>({})
  const memberMetaLoading = ref(false)
  let memberMetaQueued = false
  const busy = ref('')
  const directory = shallowRef<CompanyContext>()
  const detail = shallowRef<CompanyContext>()

  function clearSelection() {
    selectedIds.value = []
  }

  function toggleSelect(id: string, checked: boolean) {
    if (checked) {
      if (!selectedIds.value.includes(id)) selectedIds.value = [...selectedIds.value, id]
    } else {
      selectedIds.value = selectedIds.value.filter((item) => item !== id)
    }
  }

  function selectAllVisible() {
    selectedIds.value = filtered.value.map((row) => row.id)
  }

  function closeEdit() {
    create.value = edit.value = false
    contact.value = undefined
  }
  async function saved(id?: string, customNotice?: string) {
    const person = contact.value !== undefined
    const editedCompanyId = !person && edit.value ? (id ?? selected.value?.id) : undefined
    closeEdit()
    notice.value = customNotice || (person ? 'Kontakt gespeichert.' : 'Unternehmen gespeichert.')
    if (person) {
      contacts.clear()
      loadContacts()
      dispatchTick.value++
    } else if (editedCompanyId) {
      selectedIds.value = []
      const previousSelected = selected.value
      companies.clear()
      await loadCompanies()
      let refreshed = companies.rows.value.find((row) => row.id === editedCompanyId)
      while (!refreshed && companies.props.value.more && directory.value && !directory.value.signal.aborted) {
        const before = companies.rows.value.length
        await loadCompanies()
        refreshed = companies.rows.value.find((row) => row.id === editedCompanyId)
        if (companies.rows.value.length === before || companies.props.value.failure) break
      }
      if (!directory.value || directory.value.signal.aborted) return
      if (selected.value?.id !== editedCompanyId) return
      if (refreshed) {
        selected.value = refreshed
      } else if (
        previousSelected?.id === editedCompanyId &&
        companies.props.value.failure &&
        companies.props.value.failure !== 'denied'
      ) {
        selected.value = previousSelected
      }
    } else {
      selected.value = undefined
      selectedIds.value = []
      companies.clear()
      search.value = ''
      await loadCompanies()
    }
  }
  function refreshContacts() {
    contacts.clear()
    loadContacts()
    dispatchTick.value++
  }

  const companies = pager<Company>()
  const contacts = pager<CompanyContact>()
  const members = pager<CompanyEmployee>()
  const page = companies.props
  const blockedCount = computed(() => companies.rows.value.filter((row) => !!row.archived_at).length)
  const filtered = computed(() => {
    const term = search.value.trim().toLocaleLowerCase('de')
    return companies.rows.value
      .filter((row) => {
        if (statusFilter.value === 'active' && row.archived_at) return false
        if (statusFilter.value === 'blocked' && !row.archived_at) return false
        return [row.name, row.country, row.city, row.industry, ...row.tags].some((field) =>
          field?.toLocaleLowerCase('de').includes(term),
        )
      })
      .sort((a, b) => deCollator.compare(a.name, b.name))
  })

  async function loadCompanies() {
    const ctx = directory.value
    if (!ctx) return
    await companies.load(ctx, async () => {
      const items = await readCompanies(ctx, companies.rows.value.at(-1)?.id)
      return { items, has_more: items.length === companyLimit }
    })
    if (!ctx.signal.aborted && page.value.failure === 'denied') selected.value = undefined
  }
  function loadContacts() {
    const ctx = detail.value
    const id = selected.value?.id
    if (!ctx || !id) return
    void contacts.load(ctx, async () => {
      const items = await readCompanyContacts(ctx, id, contacts.rows.value.at(-1)?.id)
      return { items, has_more: items.length === companyLimit }
    })
  }
  function loadMembers(reset = false) {
    const ctx = detail.value
    const id = selected.value?.id
    if (!ctx || !id || !canViewMembers.value) return
    if (reset) {
      members.clear()
      memberMeta.value = {}
      memberMetaQueued = false
    }
    void members
      .load(ctx, () => readCompanyEmployees(ctx, id, members.rows.value))
      .then(() => loadMemberMeta(false))
  }
  function refreshMembers() {
    loadMembers(true)
  }
  function removeMemberLocal(memberId: string) {
    members.rows.value = members.rows.value.filter((row) => row.id !== memberId)
    const nextMeta = { ...memberMeta.value }
    delete nextMeta[memberId]
    memberMeta.value = nextMeta
    const nextStates = { ...states.value }
    delete nextStates[memberId]
    states.value = nextStates
  }

  async function loadMemberMeta(force = false) {
    const ctx = detail.value
    if (!ctx || !canViewMembers.value) return
    if (memberMetaLoading.value) {
      memberMetaQueued = true
      return
    }
    const targets = members.rows.value.filter((row) => force || !memberMeta.value[row.id])
    if (!targets.length) return
    memberMetaLoading.value = true
    const next: Record<string, AccountStatusMeta> = { ...memberMeta.value }
    let index = 0
    const worker = async () => {
      while (index < targets.length && !ctx.signal.aborted) {
        const current = targets[index++]!
        try {
          const result = await readAccounts(ctx.client, ctx.session, current.id, 0, ctx.signal)
          const match = result.rows.find((row) => row.id === current.id)?.account
          if (match && !ctx.signal.aborted) {
            next[current.id] = {
              email: match.email,
              email_confirmed_at: match.email_confirmed_at,
              last_sign_in_at: match.last_sign_in_at,
              invite_status: match.invite_status,
              invite_sent_at: match.invite_sent_at,
            }
          }
        } catch {
          // Keep existing display if individual status lookup fails or is unauthorized.
        }
      }
    }
    try {
      await Promise.all(Array.from({ length: Math.min(4, targets.length) }, () => worker()))
      if (!ctx.signal.aborted) memberMeta.value = next
    } finally {
      if (!ctx.signal.aborted) {
        memberMetaLoading.value = false
        if (memberMetaQueued) {
          memberMetaQueued = false
          void loadMemberMeta(false)
        }
      }
    }
  }

  async function setCompanyArchived(ctx: CompanyContext, company: Company, archived: boolean) {
    const original = await freshFields(ctx, company)
    if (ctx.signal.aborted) return
    const savedId = z.uuid().parse(
      await scopedRpc(ctx, 'save_organisation', {
        p_id: company.id,
        p_payload: companyPayload({ ...original, archived }, false),
      }),
    )
    if (savedId !== company.id) throw new Error('changed')
    invalidatePortalQueries('companies:')
  }

  async function toggleCompanyBlock(company: Company) {
    const ctx = directory.value
    if (!ctx || blocking.value || bulkBusy.value) return
    blocking.value = true
    blockError.value = ''
    try {
      await setCompanyArchived(ctx, company, !company.archived_at)
      if (ctx.signal.aborted) return
      notice.value = company.archived_at ? 'Unternehmen entsperrt.' : 'Unternehmen gesperrt.'
      selected.value = undefined
      selectedIds.value = []
      companies.clear()
      await loadCompanies()
    } catch (error) {
      if (!ctx.signal.aborted)
        blockError.value =
          error instanceof Error && error.message === 'changed'
            ? 'Unternehmensdaten wurden geändert. Bitte aktualisiere die Liste.'
            : 'Statusänderung nicht bestätigt. Bitte prüfe den aktuellen Stand.'
    } finally {
      if (!ctx.signal.aborted) blocking.value = false
    }
  }

  async function bulkSetArchived(archive: boolean) {
    const ctx = directory.value
    if (!ctx || blocking.value || bulkBusy.value || !selectedIds.value.length) return
    const idSet = new Set(selectedIds.value)
    const targets = filtered.value.filter((row) => idSet.has(row.id) && Boolean(row.archived_at) !== archive)
    if (!targets.length) {
      notice.value = ''
      blockError.value = archive
        ? 'Keine aktiven Unternehmen ausgewählt.'
        : 'Keine gesperrten Unternehmen ausgewählt.'
      return
    }
    bulkBusy.value = true
    blocking.value = true
    notice.value = ''
    blockError.value = ''
    let succeeded = 0
    let failed = 0
    try {
      for (const company of targets) {
        if (ctx.signal.aborted) return
        try {
          await setCompanyArchived(ctx, company, archive)
          if (ctx.signal.aborted) return
          succeeded++
        } catch {
          failed++
        }
      }
      if (ctx.signal.aborted) return
      selected.value = undefined
      selectedIds.value = []
      companies.clear()
      await loadCompanies()
      if (succeeded) {
        notice.value = archive ? `${succeeded} Unternehmen gesperrt.` : `${succeeded} Unternehmen entsperrt.`
      }
      if (failed) {
        blockError.value = `${failed} Statusänderung(en) konnten nicht bestätigt werden. Bitte prüfe den aktuellen Stand.`
      }
    } finally {
      if (!ctx.signal.aborted) {
        bulkBusy.value = false
        blocking.value = false
      }
    }
  }

  function refreshCompanies() {
    invalidatePortalQueries('companies:')
    companies.clear()
    return loadCompanies()
  }

  watch(
    [() => session.value?.user.id, () => permissions.value.join(',')],
    (_, __, cleanup) => {
      selected.value = undefined
      selectedIds.value = []
      directory.value = undefined
      canDeleteCompanies.value = false
      closeEdit()
      notice.value = ''
      blockError.value = ''
      blocking.value = false
      bulkBusy.value = false
      search.value = ''
      statusFilter.value = 'all'
      companies.clear()
      if (!client || !session.value || !canView.value) return
      const controller = new AbortController()
      cleanup(() => controller.abort())
      const nextDirectory: CompanyContext = {
        client,
        session: session.value,
        permissions: permissions.value,
        signal: controller.signal,
      }
      directory.value = nextDirectory
      void loadCompanies()
      void deletionAccess(nextDirectory)
        .then((access) => {
          if (!controller.signal.aborted) canDeleteCompanies.value = access.kinds.includes('organisation')
        })
        .catch(() => {
          if (!controller.signal.aborted) canDeleteCompanies.value = false
        })
    },
    { immediate: true, flush: 'sync' },
  )
  watch([statusFilter, search], () => {
    const visibleIds = new Set(filtered.value.map((row) => row.id))
    const pruned = selectedIds.value.filter((id) => visibleIds.has(id))
    if (pruned.length !== selectedIds.value.length) selectedIds.value = pruned
  })
  watch(
    selected,
    (row, _, cleanup) => {
      closeEdit()
      blockError.value = ''
      contacts.clear()
      members.clear()
      states.value = {}
      memberMeta.value = {}
      memberMetaLoading.value = false
      memberMetaQueued = false
      busy.value = ''
      detail.value = undefined
      if (!row || !directory.value) return
      const controller = new AbortController()
      cleanup(() => controller.abort())
      detail.value = { ...directory.value, signal: controller.signal }
      loadContacts()
    },
    { flush: 'sync' },
  )

  async function setup(member: CompanyEmployee) {
    const ctx = detail.value
    const row = selected.value
    if (!ctx || !row || !canViewMembers.value || busy.value || !members.rows.value.includes(member)) return
    busy.value = member.id
    const action = states.value[member.id] === 'eligible' ? 'send' : 'check'
    try {
      const result = await companySetup(ctx, row, member, action)
      if (!ctx.signal.aborted) {
        states.value[member.id] = result
        void loadMemberMeta(true)
      }
    } catch (error) {
      if (!ctx.signal.aborted) states.value[member.id] = companyFailure(error)
    } finally {
      if (!ctx.signal.aborted) busy.value = ''
    }
  }

  async function bulkSetup(targets: CompanyEmployee[]) {
    const ctx = detail.value
    const row = selected.value
    if (!ctx || !row || !canViewMembers.value || busy.value || !targets.length) return
    const allowed = targets.filter((member) => members.rows.value.includes(member))
    if (!allowed.length) return
    try {
      for (const member of allowed) {
        if (ctx.signal.aborted) return
        busy.value = member.id
        const action = states.value[member.id] === 'eligible' ? 'send' : 'check'
        try {
          states.value[member.id] = await companySetup(ctx, row, member, action)
        } catch (error) {
          if (!ctx.signal.aborted) states.value[member.id] = companyFailure(error)
        }
      }
      if (!ctx.signal.aborted) void loadMemberMeta(true)
    } finally {
      if (!ctx.signal.aborted) busy.value = ''
    }
  }

  return {
    session,
    permissions,
    search,
    statusFilter,
    blockedCount,
    selected,
    selectedIds,
    create,
    edit,
    contact,
    notice,
    blocking,
    bulkBusy,
    blockError,
    canView,
    canViewMembers,
    canDeleteCompanies,
    states,
    memberMeta,
    memberMetaLoading,
    busy,
    directory,
    detail,
    page,
    filtered,
    contacts,
    members,
    dispatchTick,
    closeEdit,
    saved,
    refreshContacts,
    refreshMembers,
    removeMemberLocal,
    loadCompanies,
    refreshCompanies,
    loadContacts,
    loadMembers,
    loadMemberMeta,
    toggleCompanyBlock,
    bulkSetArchived,
    toggleSelect,
    selectAllVisible,
    clearSelection,
    setup,
    bulkSetup,
  }
}
