<script setup lang="ts">
import { useRuntimeConfig } from '#app'
import { ref, shallowRef, onScopeDispose } from 'vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import ContractUpload from '~/components/molecules/ContractUpload.vue'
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
import { downloadContract } from '~/lib/document-download'
import { uploadDocument, uploadFailure } from '~/lib/document-upload'
const props = defineProps<{ ctx: CompanyContext; company: ContractCompany; management?: boolean }>()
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
</script>
<template>
  <section class="grid min-w-0 gap-3 text-sm">
    <Button
      class="whitespace-normal wrap-anywhere"
      variant="outline"
      :disabled="busy"
      :aria-expanded="open"
      @click="toggle"
      >{{ management ? 'Rahmenverträge' : company.name }}</Button
    >
    <template v-if="open">
      <p v-if="error" role="alert" class="text-danger">{{ error }}</p>
      <p v-if="notice" role="status">{{ notice }}</p>
      <AsyncState v-if="busy && !loaded" state="loading" />
      <template v-if="loaded">
        <ContractUpload v-if="!company.archived_at" :key="revision" :busy="busy" @upload="upload" />
        <p v-if="!rows.length">Keine Vertragsdateien hinterlegt.</p>
        <article v-for="row in rows" :key="row.id" class="grid min-w-0 gap-2 border-t pt-3">
          <Button
            class="whitespace-normal wrap-anywhere"
            variant="outline"
            :disabled="busy"
            @click="download(row)"
            >{{ row.file_name }}</Button
          >
          <p>
            {{ row.active ? 'Aktiv' : row.approved ? 'Abgelaufen' : 'Nicht freigegeben' }}
            {{ row.valid_until ? '· bis ' + row.valid_until : '' }}
          </p>
          <template v-if="review && !company.archived_at">
            <Button
              v-if="editing?.id !== row.id"
              variant="ghost"
              size="sm"
              :disabled="busy"
              @click="edit(row)"
              >Freigabe bearbeiten</Button
            >
            <template v-else>
              <label>Gültig bis (optional)<Input v-model="expiry" type="date" :disabled="busy" /></label>
              <Button :disabled="busy" @click="decide(true)">Freigabe speichern</Button>
              <Button v-if="row.approved" variant="destructive" :disabled="busy" @click="decide(false)"
                >Freigabe aufheben</Button
              >
              <Button variant="outline" :disabled="busy" @click="editing = undefined">Abbrechen</Button>
            </template>
          </template>
        </article>
        <Button v-if="more" variant="outline" :disabled="busy" @click="run(() => load())"
          >Weitere Verträge laden</Button
        >
      </template>
    </template>
  </section>
</template>
