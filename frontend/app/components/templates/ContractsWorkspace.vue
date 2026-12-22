<script setup lang="ts">
import { FilePlus2 } from 'lucide-vue-next'
import { useRoute, useRuntimeConfig } from '#app'
import { ref, computed, shallowRef, watch } from 'vue'
import { z } from 'zod'
import AsyncState from '~/components/molecules/AsyncState.vue'
import ContractCard from '~/components/molecules/ContractCard.vue'
import ContractFilesCard from '~/components/molecules/ContractFilesCard.vue'
import ContractToolbar from '~/components/molecules/ContractToolbar.vue'
import ContractRegistration from '~/components/templates/ContractRegistration.vue'
import CompanyContracts from '~/components/templates/CompanyContracts.vue'
import Alert from '~/components/ui/Alert.vue'
import Button from '~/components/ui/Button.vue'
import Card from '~/components/ui/Card.vue'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import { companyFailure, type CompanyContext } from '~/lib/company-directory'
import { membershipCompanies, type ContractCompany } from '~/lib/company-contracts'
import {
  acknowledge,
  authorizedPdf,
  contractRecords,
  ownContractFiles,
  setContractStatus,
  type Contract,
  type ContractFile,
} from '~/lib/contracts'
import { downloadContract, downloadDocument } from '~/lib/document-download'
import { uploadDocument, uploadFailure } from '~/lib/document-upload'
import { readProfileRoles } from '~/lib/profile'

const route = useRoute()
const client = usePortal()
const { session, permissions } = usePortalAuth()
const config = useRuntimeConfig().public
const manager = computed(
  () =>
    route.path === '/admin/contracts' ||
    (route.path === '/contracts' && permissions.value.includes('contracts.manage')),
)
const target = computed(() => (manager.value ? z.uuid().safeParse(route.query.user).data : undefined))
const ctx = shallowRef<CompanyContext>()
const records = shallowRef<Contract[]>()
const files = shallowRef<ContractFile[]>()
const companies = shallowRef<ContractCompany[]>([])
const failure = ref<'unavailable' | 'denied'>()
const filesFailed = ref(false)
const companyFailed = ref(false)
const busy = ref(false)
const registration = ref(false)
const query = ref('')
const limit = ref(25)
const mine = ref(false)
const confirm = ref('')
const error = ref('')
const notice = ref('')
const retry = ref(0)
const receipts = new Map<string, string>()
const filtered = computed(() => {
  const term = query.value.trim().toLocaleLowerCase('de')
  return (records.value ?? []).filter(
    (row) =>
      (!mine.value || row.user_id === session.value?.user.id) &&
      [row.title, row.user_name].some((value) => value?.toLocaleLowerCase('de').includes(term)),
  )
})
watch(
  [session, permissions, () => route.fullPath, retry],
  async (_, __, cleanup) => {
    const ctrl = new AbortController()
    cleanup(() => ctrl.abort())
    const signal = ctrl.signal
    ctx.value = undefined
    records.value = files.value = undefined
    companies.value = []
    failure.value = undefined
    registration.value = busy.value = filesFailed.value = companyFailed.value = mine.value = false
    confirm.value = error.value = notice.value = query.value = ''
    limit.value = 25
    receipts.clear()
    if (!client || !session.value) {
      failure.value = 'denied'
      return
    }
    const context = { client, session: session.value, permissions: permissions.value, signal }
    ctx.value = context
    try {
      const rows = await contractRecords(context, manager.value, target.value)
      if (signal.aborted) return
      records.value = rows
    } catch (cause) {
      if (!signal.aborted) failure.value = companyFailure(cause)
      return
    }
    if (manager.value) return
    try {
      const roles = await readProfileRoles(client, context.session, signal)
      if (signal.aborted) return
      if (roles.includes('client')) {
        try {
          const rows = await membershipCompanies(context)
          if (!signal.aborted) companies.value = rows
        } catch {
          if (!signal.aborted) companyFailed.value = true
        }
      }
      if (roles.some((role) => role === 'lecturer' || role === 'senior_lecturer')) {
        const rows = await ownContractFiles(context)
        if (!signal.aborted) files.value = rows
      }
    } catch {
      if (!signal.aborted) filesFailed.value = true
    }
  },
  { immediate: true, flush: 'sync' },
)
async function run(action: (ctx: CompanyContext) => Promise<void>) {
  const context = ctx.value
  if (!context || context.signal.aborted || busy.value) return
  busy.value = true
  error.value = notice.value = ''
  try {
    await action(context)
  } catch (cause) {
    if (!context.signal.aborted)
      error.value =
        cause instanceof Error && cause.message === 'expired'
          ? 'Ein abgelaufener Vertrag kann nicht erneut aktiviert werden.'
          : 'Aktion nicht bestätigt. Bitte aktualisiere die Ansicht.'
  } finally {
    if (!context.signal.aborted) busy.value = false
  }
}
function update(row: Contract, action: 'status' | 'receipt') {
  const key = action + row.id
  if (confirm.value !== key) {
    confirm.value = key
    return
  }
  void run(async (context) => {
    if (action === 'status') await setContractStatus(context, row)
    else {
      const request = receipts.get(row.id) ?? crypto.randomUUID()
      receipts.set(row.id, request)
      await acknowledge(context, row, request)
    }
    if (!context.signal.aborted) retry.value++
  })
}
function download(row: Contract) {
  void run(async (context) =>
    downloadContract({ ...context, config, ...(await authorizedPdf(context, row)) }),
  )
}
function upload(file: File, request: string) {
  void run(async (context) => {
    if (!files.value || manager.value) return
    try {
      await uploadDocument(
        context.client,
        context.session,
        config,
        { scope: 'personal', kind: 'contract' },
        file,
        request,
        context.signal,
      )
    } catch (cause) {
      if (!context.signal.aborted) error.value = uploadFailure(cause)
      return
    }
    const rows = await ownContractFiles(context)
    if (!context.signal.aborted) {
      files.value = rows
      notice.value = 'PDF hochgeladen. Die Registrierung erfolgt durch die Verwaltung.'
    }
  })
}
function downloadFile(file: ContractFile) {
  if (!file.current_version_id || file.status !== 'clean') return
  void run((context) =>
    downloadDocument({
      ...context,
      config,
      ownerId: context.session.user.id,
      documentId: file.id,
      expectedVersionId: file.current_version_id!,
    }),
  )
}
</script>
<template>
  <AsyncState v-if="failure" :state="failure" @retry="retry++" />
  <AsyncState v-else-if="!ctx || !records" state="loading" />
  <div v-else class="grid min-w-0 gap-4">
    <Card class="grid min-w-0 gap-3">
      <div class="flex flex-wrap items-center justify-between gap-2">
        <h2 class="text-lg font-semibold">{{ manager ? 'Vertragsverwaltung' : 'Meine Verträge' }}</h2>
        <Button v-if="manager && !registration" :disabled="busy" @click="registration = true"
          ><FilePlus2 aria-hidden="true" />Vertrag registrieren</Button
        >
      </div>
      <ContractRegistration
        v-if="manager && registration"
        :ctx="ctx"
        :target="target"
        :records="records"
        @close="registration = false"
        @saved="retry++"
      />
      <ContractToolbar
        v-else
        v-model:query="query"
        :count="filtered.length"
        :target="target"
        :manager="manager"
        :mine="mine"
        :busy="busy"
        @reset-limit="limit = 25"
        @toggle-mine="mine = !mine"
        @retry="retry++"
      />
      <Alert v-if="error" tone="destructive">{{ error }}</Alert>
      <Alert v-if="notice" tone="success">{{ notice }}</Alert>
    </Card>
    <template v-if="!registration">
      <ContractFilesCard
        v-if="files"
        :key="files.length"
        :files="files"
        :busy="busy"
        @upload="upload"
        @download-file="downloadFile"
      />
      <Card v-if="companies.length" class="grid min-w-0 gap-3"
        ><h3 class="font-semibold">Rahmenverträge meiner Unternehmen</h3>
        <CompanyContracts v-for="company in companies" :key="company.id" :ctx="ctx" :company="company" />
      </Card>
      <AsyncState v-if="filesFailed || companyFailed" state="unavailable" @retry="retry++" />
      <AsyncState
        v-if="!filtered.length && !companies.length"
        state="empty"
        message="Keine registrierten Verträge gefunden."
      />
      <ContractCard
        v-for="row in filtered.slice(0, limit)"
        :key="row.id"
        :contract="row"
        :manager="manager"
        :mine="mine"
        :is-own="row.user_id === session?.user.id"
        :busy="busy"
        :confirm-key="confirm"
        @download="download"
        @update="update"
        @cancel-confirm="confirm = ''"
      />
      <Button v-if="filtered.length > limit" variant="outline" class="justify-self-start" @click="limit += 25"
        >Weitere Verträge laden</Button
      >
    </template>
  </div>
</template>
