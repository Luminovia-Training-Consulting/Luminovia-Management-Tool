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
import { freshFields, saveCompanyFields } from '~/lib/company-edits'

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
  const canView = computed(() => !!client && !!session.value && companyAccess(permissions.value))
  const canViewMembers = computed(() => canView.value && rosterAccess(permissions.value))
  const states = ref<Record<string, CompanySetup>>({})
  const busy = ref('')
  const directory = shallowRef<CompanyContext>()
  const detail = shallowRef<CompanyContext>()

  function closeEdit() {
    create.value = edit.value = false
    contact.value = undefined
  }
  async function saved() {
    const person = contact.value !== undefined
    closeEdit()
    notice.value = person ? 'Kontakt gespeichert.' : 'Unternehmen gespeichert.'
    if (person) {
      contacts.clear()
      loadContacts()
    } else {
      selected.value = undefined
      companies.clear()
      search.value = ''
      await loadCompanies()
    }
  }
  function refreshContacts() {
    contacts.clear()
    loadContacts()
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
      .sort((a, b) => a.name.localeCompare(b.name, 'de'))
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
    if (reset) members.clear()
    void members.load(ctx, () => readCompanyEmployees(ctx, id, members.rows.value))
  }
  function refreshMembers() {
    loadMembers(true)
  }

  async function toggleCompanyBlock(company: Company) {
    const ctx = directory.value
    if (!ctx || blocking.value) return
    blocking.value = true
    blockError.value = ''
    try {
      const original = await freshFields(ctx, company)
      if (ctx.signal.aborted) return
      await saveCompanyFields(ctx, { ...original, archived: !company.archived_at }, original, company)
      if (ctx.signal.aborted) return
      notice.value = company.archived_at ? 'Unternehmen entsperrt.' : 'Unternehmen gesperrt.'
      selected.value = undefined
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

  watch(
    [() => session.value?.user.id, () => session.value?.access_token, () => permissions.value.join(',')],
    (_, __, cleanup) => {
      selected.value = undefined
      directory.value = undefined
      closeEdit()
      notice.value = ''
      blockError.value = ''
      blocking.value = false
      search.value = ''
      statusFilter.value = 'all'
      companies.clear()
      if (!client || !session.value || !canView.value) return
      const controller = new AbortController()
      cleanup(() => controller.abort())
      directory.value = {
        client,
        session: session.value,
        permissions: permissions.value,
        signal: controller.signal,
      }
      void loadCompanies()
    },
    { immediate: true, flush: 'sync' },
  )
  watch(
    selected,
    (row, _, cleanup) => {
      closeEdit()
      blockError.value = ''
      contacts.clear()
      members.clear()
      states.value = {}
      busy.value = ''
      detail.value = undefined
      if (!row || !directory.value) return
      const controller = new AbortController()
      cleanup(() => controller.abort())
      detail.value = { ...directory.value, signal: controller.signal }
      loadContacts()
      loadMembers()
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
      if (!ctx.signal.aborted) states.value[member.id] = result
    } catch (error) {
      if (!ctx.signal.aborted) states.value[member.id] = companyFailure(error)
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
    create,
    edit,
    contact,
    notice,
    blocking,
    blockError,
    canView,
    canViewMembers,
    states,
    busy,
    directory,
    detail,
    page,
    filtered,
    contacts,
    members,
    closeEdit,
    saved,
    refreshContacts,
    refreshMembers,
    loadCompanies,
    loadContacts,
    loadMembers,
    toggleCompanyBlock,
    setup,
  }
}
