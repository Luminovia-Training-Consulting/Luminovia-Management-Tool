<script setup lang="ts">
import { computed, ref, shallowRef, watch } from 'vue'
import SearchField from '~/components/atoms/SearchField.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import CompanyListCard from '~/components/organisms/CompanyListCard.vue'
import DetailInspector from '~/components/organisms/DetailInspector.vue'
import CompanyEdit from '~/components/templates/CompanyEdit.vue'
import CompanyInspectorBody from '~/components/templates/CompanyInspectorBody.vue'
import CompanyTransfer from '~/components/templates/CompanyTransfer.vue'
import Badge from '~/components/ui/Badge.vue'
import Button from '~/components/ui/Button.vue'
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
let directory: CompanyContext | undefined
let detail: CompanyContext | undefined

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
  const ctx = directory
  if (!ctx) return
  await companies.load(ctx, async () => {
    const items = await readCompanies(ctx, companies.rows.value.at(-1)?.id)
    return { items, has_more: items.length === companyLimit }
  })
  if (!ctx.signal.aborted && page.value.failure === 'denied') selected.value = undefined
}
function loadContacts() {
  const ctx = detail
  const id = selected.value?.id
  if (!ctx || !id) return
  void contacts.load(ctx, async () => {
    const items = await readCompanyContacts(ctx, id, contacts.rows.value.at(-1)?.id)
    return { items, has_more: items.length === companyLimit }
  })
}
function loadMembers() {
  const ctx = detail
  const id = selected.value?.id
  if (!ctx || !id || !canViewMembers.value) return
  void members.load(ctx, () => readCompanyEmployees(ctx, id, members.rows.value))
}

watch(
  [() => session.value?.user.id, () => session.value?.access_token, () => permissions.value.join(',')],
  (_, __, cleanup) => {
    selected.value = undefined
    directory = undefined
    closeEdit()
    notice.value = ''
    search.value = ''
    companies.clear()
    if (!client || !session.value || !canView.value) return
    const controller = new AbortController()
    cleanup(() => controller.abort())
    directory = { client, session: session.value, permissions: permissions.value, signal: controller.signal }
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
    detail = undefined
    if (!row || !directory) return
    const controller = new AbortController()
    cleanup(() => controller.abort())
    detail = { ...directory, signal: controller.signal }
    loadContacts()
    loadMembers()
  },
  { flush: 'sync' },
)

async function setup(member: CompanyEmployee) {
  const ctx = detail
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
</script>

<template>
  <AsyncState v-if="!canView" state="denied" />
  <div v-else class="flex items-start gap-6">
    <section class="grid min-w-0 flex-1 gap-4" aria-label="Unternehmensverzeichnis">
      <SearchField
        v-model="search"
        label="Geladene Unternehmen durchsuchen"
        placeholder="Name, Ort oder Branche"
      />
      <CompanyListCard
        :filtered="filtered"
        :total-loaded="page.rows.length"
        :selected-id="selected?.id"
        :loading="page.loading"
        :failure="page.failure"
        :more="page.more"
        @select="selected = $event"
        @retry="loadCompanies"
        @load-more="loadCompanies"
      >
        <template #header-actions>
          <p v-if="notice" role="status" class="text-sm">{{ notice }}</p>
          <Button v-if="!create" :disabled="page.loading" @click="create = true">Unternehmen anlegen</Button>
          <CompanyEdit v-else-if="directory" :ctx="directory" @cancel="closeEdit" @saved="saved" />
          <CompanyTransfer v-if="directory && !create" :ctx="directory" @changed="saved" />
        </template>
      </CompanyListCard>
    </section>
    <DetailInspector
      :open="!!selected"
      :title="selected?.name ?? 'Unternehmen'"
      :description="[selected?.city, selected?.country].filter(Boolean).join(', ')"
      @update:open="!$event && (selected = undefined)"
    >
      <template v-if="selected" #metadata>
        <Badge :variant="selected.archived_at ? 'secondary' : 'success'">{{
          selected.archived_at ? 'Archiviert' : 'Aktiv'
        }}</Badge>
        <Badge v-for="tag in selected.tags" :key="tag" variant="outline" class="wrap-anywhere">{{
          tag
        }}</Badge>
      </template>
      <CompanyInspectorBody
        v-if="selected"
        :detail="detail"
        :selected="selected"
        :edit="edit"
        :contact="contact"
        :permissions="permissions"
        :actor="session?.user.id ?? ''"
        :can-view-members="canViewMembers"
        :contacts-state="contacts.props.value"
        :members-state="members.props.value"
        :states="states"
        :busy="busy"
        @cancel="closeEdit"
        @saved="saved"
        @start-edit="edit = true"
        @refresh-contacts="refreshContacts"
        @load-contacts="loadContacts"
        @edit-contact="contact = $event"
        @load-members="loadMembers"
        @setup="setup"
      />
    </DetailInspector>
  </div>
</template>
