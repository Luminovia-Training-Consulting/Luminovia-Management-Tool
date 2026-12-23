<script setup lang="ts">
import { Download, FilePlus2 } from 'lucide-vue-next'
import { useRoute, useRuntimeConfig } from '#app'
import { ref, computed, defineAsyncComponent, shallowRef, watch } from 'vue'
import { z } from 'zod'
import InfiniteSentinel from '~/components/atoms/InfiniteSentinel.vue'
import PageHeader from '~/components/atoms/PageHeader.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import ContractCard from '~/components/molecules/ContractCard.vue'
import ContractFilesCard from '~/components/molecules/ContractFilesCard.vue'
import ContractToolbar from '~/components/molecules/ContractToolbar.vue'
import Alert from '~/components/ui/Alert.vue'
import Button from '~/components/ui/Button.vue'
import Card from '~/components/ui/Card.vue'
import Dialog from '~/components/ui/Dialog.vue'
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
import { downloadCsv } from '~/lib/csv-export'
import { downloadContract, downloadDocument } from '~/lib/document-download'
import { uploadDocument, uploadFailure } from '~/lib/document-upload'
import { deletionAccess } from '~/lib/entity-removal'
import { formatDateTimeDe } from '~/lib/format-cache'
import { readProfileRoles } from '~/lib/profile'
import { scopedRpc } from '~/lib/scoped-rpc'

const CompanyContracts = defineAsyncComponent(() => import('~/components/templates/CompanyContracts.vue'))
const ContractRegistration = defineAsyncComponent(
  () => import('~/components/templates/ContractRegistration.vue'),
)
const PermanentDeletionDialog = defineAsyncComponent(
  () => import('~/components/templates/PermanentDeletionDialog.vue'),
)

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
const canDeleteContract = ref(false)
const deletingContract = shallowRef<Contract>()
const selectedIds = shallowRef<string[]>([])
const confirmBulk = ref<'activate' | 'deactivate' | null>(null)
const query = ref('')
const limit = ref(25)
const mine = ref(false)
const confirm = ref('')
const error = ref('')
const notice = ref('')
const retry = ref(0)
let nextNotice = ''
const receipts = new Map<string, string>()
const filtered = computed(() => {
  const term = query.value.trim().toLocaleLowerCase('de')
  return (records.value ?? []).filter(
    (row) =>
      (!mine.value || row.user_id === session.value?.user.id) &&
      [row.title, row.user_name].some((value) => value?.toLocaleLowerCase('de').includes(term)),
  )
})
watch([query, mine], () => {
  selectedIds.value = []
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
    selectedIds.value = []
    confirmBulk.value = null
    failure.value = undefined
    registration.value =
      busy.value =
      filesFailed.value =
      companyFailed.value =
      mine.value =
      canDeleteContract.value =
        false
    deletingContract.value = undefined
    confirm.value = error.value = query.value = ''
    notice.value = nextNotice
    nextNotice = ''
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
      if (!signal.aborted) {
        notice.value = ''
        failure.value = companyFailure(cause)
      }
      return
    }
    if (manager.value) {
      try {
        const roles = await readProfileRoles(client, context.session, signal)
        if (signal.aborted) return
        if (roles.some((role) => role === 'admin' || role === 'owner')) {
          const access = await deletionAccess(context)
          if (!signal.aborted) canDeleteContract.value = access.kinds.includes('contract')
        }
      } catch {
        if (!signal.aborted) canDeleteContract.value = false
      }
      return
    }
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
function toggleSelect(contractId: string, checked: boolean) {
  if (checked) {
    if (!selectedIds.value.includes(contractId)) selectedIds.value = [...selectedIds.value, contractId]
  } else {
    selectedIds.value = selectedIds.value.filter((item) => item !== contractId)
  }
}
function selectAllVisible() {
  selectedIds.value = filtered.value.map((row) => row.id)
}
function clearSelection() {
  selectedIds.value = []
}
function exportContractsCsv() {
  if (!filtered.value.length) return
  downloadCsv(
    'luminovia-vertraege.csv',
    ['Titel', 'Person', 'Typ', 'Version', 'Status', 'Gültig ab', 'Gültig bis', 'Empfang bestätigt'],
    filtered.value.map((row) => [
      row.title,
      row.user_name ?? '',
      row.kind === 'master' ? 'Hauptvertrag' : 'Nachtrag',
      row.version,
      row.status,
      formatDateTimeDe(row.effective_from),
      row.expires_at ? formatDateTimeDe(row.expires_at) : 'Unbefristet',
      row.acknowledged_at ? formatDateTimeDe(row.acknowledged_at) : '',
    ]),
  )
}
function runBulkStatus() {
  const mode = confirmBulk.value
  confirmBulk.value = null
  if (!mode || !manager.value || mine.value) return
  const wantActive = mode === 'activate'
  const idSet = new Set(selectedIds.value)
  const targets = filtered.value.filter(
    (row) => idSet.has(row.id) && (row.status === 'active') !== wantActive,
  )
  if (!targets.length) {
    error.value = wantActive ? 'Keine inaktiven Verträge ausgewählt.' : 'Keine aktiven Verträge ausgewählt.'
    return
  }
  void run(async (context) => {
    let ok = 0
    let failed = 0
    for (const row of targets) {
      if (context.signal.aborted) return
      try {
        await setContractStatus(context, row)
        ok++
      } catch {
        failed++
      }
    }
    if (!context.signal.aborted) {
      selectedIds.value = []
      nextNotice = failed
        ? `${ok} Vertrag/Verträge aktualisiert, ${failed} fehlgeschlagen (ggf. abgelaufen oder geändert).`
        : wantActive
          ? `${ok} Vertrag/Verträge aktiviert.`
          : `${ok} Vertrag/Verträge beendet.`
      retry.value++
    }
  })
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
function removeContractFile(file: ContractFile) {
  void run(async (context) => {
    if (!files.value || manager.value) return
    try {
      await scopedRpc(context, 'rename_document', {
        p_id: file.id,
        p_name: file.original_name,
        p_delete: true,
      })
    } catch {
      if (!context.signal.aborted) {
        error.value =
          'Die Datei konnte nicht gelöscht werden. Verknüpfte Vertragsdateien können nicht entfernt werden.'
      }
      return
    }
    const rows = await ownContractFiles(context)
    if (!context.signal.aborted) {
      files.value = rows
      notice.value = 'Vertragsdatei gelöscht.'
    }
  })
}
function openContractDeletion(row: Contract) {
  if (!canDeleteContract.value || mine.value || busy.value) return
  confirm.value = ''
  error.value = notice.value = ''
  deletingContract.value = row
}
function onContractDeleted() {
  deletingContract.value = undefined
  nextNotice = 'Vertrag endgültig gelöscht.'
  retry.value++
}
</script>
<template>
  <AsyncState v-if="failure" :state="failure" @retry="retry++" />
  <AsyncState v-else-if="!ctx || !records" state="loading" />
  <div v-else class="grid min-w-0 gap-4">
    <PageHeader
      :level="2"
      accent="mint"
      :title="manager ? 'Vertragsverwaltung' : 'Meine Verträge'"
      :description="
        manager
          ? 'Registrierte Verträge prüfen, aktualisieren und neue Dokumente hinterlegen.'
          : 'Eigene Verträge, Vertragsdateien und Rahmenverträge einsehen.'
      "
    >
      <template v-if="!registration" #actions>
        <Button
          variant="outline"
          size="sm"
          shape="pill"
          :disabled="busy || !filtered.length"
          @click="exportContractsCsv"
        >
          <Download class="size-4" aria-hidden="true" />
          CSV exportieren
        </Button>
        <Button v-if="manager" variant="brand" shape="pill" :disabled="busy" @click="registration = true"
          ><FilePlus2 aria-hidden="true" />Vertrag registrieren</Button
        >
      </template>
    </PageHeader>
    <Card accent="mint" class="grid min-w-0 gap-3 rounded-2xl">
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
      <div
        v-if="manager && !mine && !registration && filtered.length"
        class="flex flex-wrap items-center gap-2 rounded-xl border border-hairline/80 bg-surface-muted/35 px-3 py-2 text-xs"
        role="region"
        aria-label="Sammelaktionen für Verträge"
      >
        <span class="font-medium tabular-nums">{{ selectedIds.length }} ausgewählt</span>
        <Button
          size="sm"
          variant="outline"
          shape="pill"
          :disabled="busy || selectedIds.length === filtered.length"
          @click="selectAllVisible"
        >
          Alle auswählen
        </Button>
        <Button
          v-if="selectedIds.length"
          size="sm"
          variant="ghost"
          shape="pill"
          :disabled="busy"
          @click="clearSelection"
        >
          Auswahl aufheben
        </Button>
        <template v-if="selectedIds.length">
          <Button size="sm" variant="outline" shape="pill" :disabled="busy" @click="confirmBulk = 'activate'">
            Aktivieren
          </Button>
          <Button
            size="sm"
            variant="destructive"
            shape="pill"
            :disabled="busy"
            @click="confirmBulk = 'deactivate'"
          >
            Beenden
          </Button>
        </template>
      </div>
      <Alert v-if="error" tone="destructive">{{ error }}</Alert>
      <Alert v-if="notice" tone="success">{{ notice }}</Alert>
    </Card>
    <template v-if="!registration">
      <ContractFilesCard
        v-if="files"
        :key="files.length"
        :files="files"
        :busy="busy"
        :deletable="true"
        @upload="upload"
        @download-file="downloadFile"
        @remove-file="removeContractFile"
      />
      <Card v-if="companies.length" accent="mint" class="grid min-w-0 gap-3 rounded-2xl"
        ><h3 class="font-display font-semibold">Rahmenverträge meiner Unternehmen</h3>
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
        :deletable="canDeleteContract && !mine"
        :selectable="manager && !mine"
        :selected="selectedIds.includes(row.id)"
        @download="download"
        @update="update"
        @cancel-confirm="confirm = ''"
        @remove="openContractDeletion"
        @toggle-select="toggleSelect"
      />
      <InfiniteSentinel v-if="filtered.length > limit" @visible="limit += 25" />
    </template>
    <Dialog
      v-if="confirmBulk"
      :open="!!confirmBulk"
      :title="confirmBulk === 'activate' ? 'Ausgewählte Verträge aktivieren' : 'Ausgewählte Verträge beenden'"
      :description="`${selectedIds.length} ausgewählte Verträge.`"
      @update:open="!$event && !busy && (confirmBulk = null)"
    >
      <p class="text-sm text-muted-foreground">
        {{
          confirmBulk === 'activate'
            ? 'Nicht abgelaufene inaktive Verträge in der Auswahl werden aktiviert.'
            : 'Die ausgewählten aktiven Verträge werden auf „Abgelaufen“ gesetzt.'
        }}
      </p>
      <template #footer>
        <div class="flex flex-wrap justify-end gap-2">
          <Button variant="outline" shape="pill" :disabled="busy" @click="confirmBulk = null"
            >Abbrechen</Button
          >
          <Button
            :variant="confirmBulk === 'activate' ? 'default' : 'destructive'"
            shape="pill"
            :disabled="busy"
            @click="runBulkStatus"
          >
            {{ confirmBulk === 'activate' ? 'Aktivieren bestätigen' : 'Beenden bestätigen' }}
          </Button>
        </div>
      </template>
    </Dialog>
    <PermanentDeletionDialog
      v-if="ctx && deletingContract"
      :open="!!deletingContract"
      :ctx="ctx"
      kind="contract"
      :target-id="deletingContract.id"
      :target-label="deletingContract.title"
      @update:open="
        (value) => {
          if (!value) deletingContract = undefined
        }
      "
      @deleted="onContractDeleted"
    />
  </div>
</template>
