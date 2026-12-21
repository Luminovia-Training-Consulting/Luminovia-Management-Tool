<script setup lang="ts">
import { computed, ref, shallowRef, watch } from 'vue'
import { Building2, ChevronRight } from 'lucide-vue-next'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import SearchField from '~/components/atoms/SearchField.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import CompanyContacts from '~/components/molecules/CompanyContacts.vue'
import CompanyMembers from '~/components/organisms/CompanyMembers.vue'
import CompanyEdit from '~/components/templates/CompanyEdit.vue'
import CoursePresetEditor from './CoursePresetEditor.vue'
import CompanyTransfer from './CompanyTransfer.vue'
import CompanyRoster from './CompanyRoster.vue'
import CompanyContracts from '~/components/templates/CompanyContracts.vue'
import CustomerVisibility from '~/components/templates/CustomerVisibility.vue'
import CompanyParticipants from '~/components/templates/CompanyParticipants.vue'
import DetailInspector from '~/components/organisms/DetailInspector.vue'
import Badge from '~/components/ui/Badge.vue'
import Button from '~/components/ui/Button.vue'
import Card from '~/components/ui/Card.vue'
import { cn } from '~/lib/utils'
import {
  companyAccess,
  rosterAccess,
  companyLimit,
  companyFailure,
  companySetup,
  readCompanies,
  readCompanyContacts,
  readCompanyEmployees,
  type Company,
  type CompanyContext,
  type CompanyContact,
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
const canView = computed(() => !!client && !!session.value && companyAccess(permissions.value))
const canViewMembers = computed(() => canView.value && rosterAccess(permissions.value))
const states = ref<Record<string, CompanySetup>>({})
const busy = ref('')
function refreshContacts() {
  contacts.clear()
  loadContacts()
}
let directory: CompanyContext | undefined
let detail: CompanyContext | undefined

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
      const page = await request()
      if (ctx.signal.aborted) return
      rows.value = [...rows.value, ...page.items]
      more.value = page.has_more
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
  const ctx = detail,
    id = selected.value?.id
  if (!ctx || !id) return
  void contacts.load(ctx, async () => {
    const items = await readCompanyContacts(ctx, id, contacts.rows.value.at(-1)?.id)
    return { items, has_more: items.length === companyLimit }
  })
}
function loadMembers() {
  const ctx = detail,
    id = selected.value?.id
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
      <Card class="min-w-0 space-y-3">
        <p v-if="notice" role="status" class="text-sm">{{ notice }}</p>
        <Button v-if="!create" :disabled="page.loading" @click="create = true">Unternehmen anlegen</Button>
        <CompanyEdit v-else-if="directory" :ctx="directory" @cancel="closeEdit" @saved="saved" />
        <CompanyTransfer v-if="directory && !create" :ctx="directory" @changed="saved" />
        <header class="flex flex-wrap items-center justify-between gap-2">
          <h2 class="font-semibold">Unternehmen</h2>
          <span class="text-xs text-muted-foreground" aria-live="polite"
            >{{ filtered.length }} von {{ page.rows.length }} geladen</span
          >
        </header>
        <ul class="divide-y divide-hairline">
          <li v-for="company in filtered" :key="company.id">
            <Button
              variant="ghost"
              :aria-expanded="selected?.id === company.id"
              :class="
                cn(
                  'w-full justify-start gap-3 px-3 py-4 text-left whitespace-normal',
                  selected?.id === company.id && 'bg-primary/5',
                )
              "
              @click="selected = company"
            >
              <Building2 class="shrink-0 text-muted-foreground" aria-hidden="true" />
              <span class="grid min-w-0 flex-1 gap-1">
                <strong class="font-semibold wrap-anywhere">{{ company.name }}</strong>
                <span class="text-xs font-normal text-muted-foreground wrap-anywhere">{{
                  [company.city, company.country, company.industry].filter(Boolean).join(' · ')
                }}</span>
              </span>
              <Badge v-if="company.archived_at" variant="secondary">Archiviert</Badge>
              <ChevronRight class="shrink-0 text-muted-foreground" aria-hidden="true" />
            </Button>
          </li>
        </ul>
        <AsyncState v-if="page.loading" state="loading" />
        <AsyncState v-else-if="page.failure" :state="page.failure" @retry="loadCompanies" />
        <AsyncState
          v-else-if="!filtered.length"
          state="empty"
          message="Keine passenden Unternehmen geladen."
        />
        <Button
          v-if="page.more && !page.loading && !page.failure"
          variant="outline"
          class="w-full"
          @click="loadCompanies"
          >Weitere Unternehmen laden</Button
        >
      </Card>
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
      <CompanyEdit
        v-if="detail && selected && (edit || contact !== undefined)"
        :ctx="detail"
        :company="selected"
        :person="contact"
        @cancel="closeEdit"
        @saved="saved"
      />
      <template v-else-if="selected">
        <Button variant="outline" @click="edit = true">Unternehmen bearbeiten</Button>
        <CompanyTransfer
          v-if="detail && !selected.archived_at"
          :key="'transfer-' + selected.id"
          :ctx="detail"
          :company="selected"
          :contacts="contacts.rows.value"
          @changed="refreshContacts"
        />
        <Button v-if="canViewMembers && !selected.archived_at" variant="outline" as-child
          ><NuxtLink :to="'/admin/accounts?company=' + selected.id">Firmenkonto einladen</NuxtLink></Button
        >
        <CustomerVisibility
          v-if="
            detail &&
            permissions.includes('jobs.manage') &&
            permissions.includes('organisations.manage') &&
            !selected.archived_at
          "
          :key="'visibility-' + selected.id"
          :ctx="detail"
          :company="selected.id"
        />
        <CompanyContracts
          v-if="detail && permissions.includes('contracts.manage')"
          :key="'contract-' + selected.id"
          :ctx="detail"
          :company="selected"
          management
        />
        <p v-if="selected.industry || selected.time_zone" class="text-sm text-muted-foreground wrap-anywhere">
          {{ [selected.industry, selected.time_zone].filter(Boolean).join(' · ') }}
        </p>
        <CompanyMembers
          v-if="canViewMembers"
          v-bind="members.props.value"
          :actor="session?.user.id ?? ''"
          :company="selected"
          :states="states"
          :busy="busy"
          @setup="setup"
          @load="loadMembers"
        />
        <CoursePresetEditor
          v-if="detail && !selected.archived_at && permissions.includes('courses.manage')"
          :key="'presets-' + selected.id"
          :company="selected.id"
          :contacts="contacts.rows.value"
        />
        <CompanyRoster
          v-if="detail && !selected.archived_at"
          :key="'roster-' + selected.id"
          :ctx="detail"
          :company="selected"
        />
        <CompanyParticipants
          v-if="detail && !selected.archived_at && permissions.includes('courses.manage')"
          :key="selected.id"
          :ctx="detail"
          :company="selected"
        />
        <CompanyContacts v-bind="contacts.props.value" @load="loadContacts" @edit="contact = $event" />
      </template>
    </DetailInspector>
  </div>
</template>
