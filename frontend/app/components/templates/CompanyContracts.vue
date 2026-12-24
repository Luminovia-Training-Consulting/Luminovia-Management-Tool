<script setup lang="ts">
import { Download } from 'lucide-vue-next'
import { useRuntimeConfig } from '#app'
import { onMounted, onScopeDispose, ref, shallowRef } from 'vue'
import InfiniteSentinel from '~/components/atoms/InfiniteSentinel.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import ContractUpload from '~/components/molecules/ContractUpload.vue'
import Alert from '~/components/ui/Alert.vue'
import Badge from '~/components/ui/Badge.vue'
import Button from '~/components/ui/Button.vue'
import Input from '~/components/ui/Input.vue'
import {
  companyContracts,
  reviewContract,
  managerContracts,
  type ContractCompany,
  type CompanyContract,
} from '~/lib/company-contracts'
import type { CompanyContext } from '~/lib/company-directory'
import { downloadCsv } from '~/lib/csv-export'
import { downloadContract } from '~/lib/document-download'
import { uploadDocument, uploadFailure } from '~/lib/document-upload'
import { formatDateDe } from '~/lib/format-cache'
const props = defineProps<{
  ctx: CompanyContext
  company: ContractCompany
  management?: boolean
  autoOpen?: boolean
}>()
const config = useRuntimeConfig().public
const controller = new AbortController()
const ctx = { ...props.ctx, signal: AbortSignal.any([controller.signal, props.ctx.signal]) }
onScopeDispose(() => controller.abort())
const open = ref(false)
const loaded = ref(false)
const rows = shallowRef<CompanyContract[]>([])
const more = ref(false)
const review = ref(false)
const busy = ref(false)
const error = ref('')
const notice = ref('')
const revision = ref(0)
const editing = shallowRef<CompanyContract>()
const expiry = ref('')
function formatDate(value: string) {
  const iso = /^\d{4}-\d{2}-\d{2}$/.test(value) ? value + 'T00:00:00Z' : value
  const time = Date.parse(iso)
  if (!Number.isFinite(time)) return value
  return formatDateDe(time, 'UTC')
}
async function load(reset = false) {
  if (reset) {
    rows.value = []
    loaded.value = false
    more.value = false
    review.value = !!props.management && managerContracts(ctx)
    editing.value = undefined
  }
  const page = await companyContracts(ctx, props.company.id, rows.value.at(-1))
  if (ctx.signal.aborted) return
  rows.value = [...rows.value, ...page.items]
  more.value = page.has_more
  review.value = review.value && page.can_review
  loaded.value = true
}
async function run(action: () => Promise<void>) {
  if (busy.value || ctx.signal.aborted) return
  busy.value = true
  error.value = notice.value = ''
  try {
    await action()
  } catch (cause) {
    if (!ctx.signal.aborted)
      error.value =
        cause instanceof Error && cause.message === 'changed'
          ? 'Vertrag wurde geändert. Bitte öffne ihn erneut.'
          : 'Anfrage nicht bestätigt. Bitte prüfe den aktuellen Stand.'
  } finally {
    if (!ctx.signal.aborted) busy.value = false
  }
}
function toggle() {
  open.value = !open.value
  if (open.value) void run(() => load(true))
  else rows.value = []
}
function upload(file: File, request: string) {
  if (props.company.archived_at || !loaded.value || (props.management && !managerContracts(ctx))) return
  void run(async () => {
    try {
      await uploadDocument(
        ctx.client,
        ctx.session,
        config,
        { scope: 'organisation', kind: 'organisation_contract', organisationId: props.company.id },
        file,
        request,
        ctx.signal,
      )
    } catch (cause) {
      error.value = uploadFailure(cause)
      return
    }
    revision.value++
    await load(true)
    notice.value = 'Vertragsdatei gespeichert.'
  })
}
function edit(row: CompanyContract) {
  editing.value = row
  expiry.value = row.valid_until ?? ''
}
function decide(approved: boolean) {
  const item = editing.value
  if (!item || !review.value) return
  void run(async () => {
    await reviewContract(ctx, props.company, item, approved, expiry.value)
    await load(true)
    notice.value = approved ? 'Vertrag freigegeben.' : 'Freigabe aufgehoben.'
  })
}
function download(row: CompanyContract) {
  void run(() =>
    downloadContract({
      ...ctx,
      config,
      organisationId: props.company.id,
      documentId: row.id,
      name: row.file_name,
    }),
  )
}
function exportContractsCsv() {
  if (!rows.value.length) return
  downloadCsv(
    `rahmenvertraege-${
      props.company.name
        .toLocaleLowerCase('de')
        .replace(/[^a-z0-9]+/g, '-')
        .replace(/^-|-$/g, '') || 'unternehmen'
    }.csv`,
    ['Datei', 'Status', 'Freigegeben', 'Gültig bis'],
    rows.value.map((row) => [
      row.file_name,
      row.active ? 'Aktiv' : row.approved ? 'Abgelaufen' : 'Nicht freigegeben',
      row.approved ? 'Ja' : 'Nein',
      row.valid_until ? formatDate(row.valid_until) : '',
    ]),
  )
}
onMounted(() => {
  if (props.autoOpen && !open.value) {
    open.value = true
    void run(() => load(true))
  }
})
</script>
<template>
  <section class="grid min-w-0 gap-3 text-sm">
    <div v-if="!autoOpen" class="flex flex-wrap items-center gap-2">
      <Button
        class="justify-self-start whitespace-normal wrap-anywhere"
        variant="outline"
        :disabled="busy"
        :aria-expanded="open"
        @click="toggle"
        >{{ management ? 'Rahmenverträge' : company.name }}</Button
      >
      <Button
        v-if="open && rows.length"
        variant="outline"
        size="sm"
        shape="pill"
        :disabled="busy"
        @click="exportContractsCsv"
      >
        <Download class="size-4" aria-hidden="true" />
        CSV exportieren
      </Button>
    </div>
    <div v-else class="flex flex-wrap items-center justify-between gap-2">
      <h3 class="font-semibold">{{ management ? 'Rahmenverträge' : company.name }}</h3>
      <div class="flex flex-wrap items-center gap-2">
        <Button
          v-if="open && rows.length"
          variant="outline"
          size="sm"
          shape="pill"
          :disabled="busy"
          @click="exportContractsCsv"
        >
          <Download class="size-4" aria-hidden="true" />
          CSV exportieren
        </Button>
        <Button variant="outline" size="sm" :disabled="busy" @click="run(() => load(true))">
          Liste aktualisieren
        </Button>
      </div>
    </div>
    <template v-if="open">
      <Alert v-if="error" tone="destructive">{{ error }}</Alert>
      <Alert v-if="notice" tone="success">{{ notice }}</Alert>
      <AsyncState v-if="busy && !loaded" state="loading" />
      <template v-if="loaded">
        <ContractUpload v-if="!company.archived_at" :key="revision" :busy="busy" @upload="upload" />
        <AsyncState v-if="!rows.length" state="empty" message="Keine Vertragsdateien hinterlegt." />
        <article
          v-for="row in rows"
          :key="row.id"
          class="list-row-virtual grid min-w-0 gap-2 border-t border-hairline pt-3"
        >
          <div class="flex flex-wrap items-center gap-2">
            <Button
              class="justify-self-start whitespace-normal wrap-anywhere"
              variant="outline"
              size="sm"
              :disabled="busy"
              @click="download(row)"
              >{{ row.file_name }}</Button
            >
            <Badge :variant="row.active ? 'success' : row.approved ? 'warning' : 'secondary'">
              {{ row.active ? 'Aktiv' : row.approved ? 'Abgelaufen' : 'Nicht freigegeben' }}
            </Badge>
            <span v-if="row.valid_until" class="text-xs text-muted-foreground">
              Gültig bis {{ formatDate(row.valid_until) }}
            </span>
          </div>
          <template v-if="review && !company.archived_at">
            <Button
              v-if="editing?.id !== row.id"
              variant="ghost"
              size="sm"
              class="justify-self-start"
              :disabled="busy"
              @click="edit(row)"
              >Freigabe bearbeiten</Button
            >
            <div v-else class="grid gap-2">
              <label class="grid gap-1 text-sm">
                <span class="font-medium">Gültig bis (optional)</span>
                <Input v-model="expiry" type="date" :disabled="busy" />
              </label>
              <div class="flex flex-wrap gap-2">
                <Button size="sm" :disabled="busy" @click="decide(true)">Freigabe speichern</Button>
                <Button
                  v-if="row.approved"
                  size="sm"
                  variant="destructive"
                  :disabled="busy"
                  @click="decide(false)"
                  >Freigabe aufheben</Button
                >
                <Button size="sm" variant="outline" :disabled="busy" @click="editing = undefined">
                  Abbrechen
                </Button>
              </div>
            </div>
          </template>
        </article>
        <InfiniteSentinel v-if="more && !busy && !error" @visible="run(() => load())" />
      </template>
    </template>
  </section>
</template>
