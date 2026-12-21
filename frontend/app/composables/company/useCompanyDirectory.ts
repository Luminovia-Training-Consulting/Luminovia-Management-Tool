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

function pager<T>() {
  const rows = shallowRef<T[]>([])
  const loading = ref(false)
  const failure = ref<'unavailable' | 'denied'>()
  const more = ref(false)
  function clear() {
    rows.value = []
    failure.value = undefined
    loading.value = more.value = false
  }
  async function load(ctx: CompanyContext, request: () => Promise<{ items: T[]; has_more: boolean }>) {
    if (loading.value || ctx.signal.aborted) return
    loading.value = true
    failure.value = undefined
    try {
      const pageData = await request()
      if (ctx.signal.aborted) return
      rows.value = [...rows.value, ...pageData.items]
      more.value = pageData.has_more
    } catch (error) {
      if (ctx.signal.aborted) return
      failure.value = companyFailure(error)
      if (failure.value === 'denied') {
        rows.value = []
        more.value = false
      }
    } finally {
      if (!ctx.signal.aborted) loading.value = false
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

/** Manages company directory pagination, contacts, employees, inspector editing, and setup invites. */
export function useCompanyDirectory() {
  const client = usePortal()
  const { session, permissions } = usePortalAuth()
  const search = ref('')
  const selected = shallowRef<Company>()
  const create = ref(false)
  const edit = ref(false)
  const contact = shallowRef<CompanyContact | null>()
  const notice = ref('')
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
  const filtered = computed(() => {
    const term = search.value.trim().toLocaleLowerCase('de')
    return companies.rows.value
      .filter((row) =>
        [row.name, row.country, row.city, row.industry, ...row.tags].some((field) =>
          field?.toLocaleLowerCase('de').includes(term),
        ),
      )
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
  function loadMembers() {
    const ctx = detail.value
    const id = selected.value?.id
    if (!ctx || !id || !canViewMembers.value) return
    void members.load(ctx, () => readCompanyEmployees(ctx, id, members.rows.value))
  }

  watch(
    [() => session.value?.user.id, () => session.value?.access_token, () => permissions.value.join(',')],
    (_, __, cleanup) => {
      selected.value = undefined
      directory.value = undefined
      closeEdit()
      notice.value = ''
      search.value = ''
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
    selected,
    create,
    edit,
    contact,
    notice,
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
    loadCompanies,
    loadContacts,
    loadMembers,
    setup,
  }
}
