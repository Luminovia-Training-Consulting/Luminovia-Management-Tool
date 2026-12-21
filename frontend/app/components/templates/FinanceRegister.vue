<script setup lang="ts">
import { computed, ref, reactive, shallowRef, onMounted, onScopeDispose, watch } from 'vue'
import { invoiceMetadataTemplate, readInvoiceMetadata } from '../../../shared/finance/invoice-metadata'
import { saveBlob } from '~/lib/document-download'
import { useRuntimeConfig } from '#app'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import { uploadDocument, uploadFailure } from '~/lib/document-upload'
import { financeError, money } from '~/lib/finance'
import { requestKey, type Attempt } from '~/lib/finance-actions'
import {
  accountingAmount,
  accountingCents,
  type AccountingClaim,
  type SettlementInvoice,
} from '~/lib/finance-ledger-schema'
import {
  assertCustomerManager,
  claimCandidates,
  registerCommand,
  writeCustomer,
} from '~/lib/finance-settlement'
import type { FinanceRequest } from '~/lib/finance-routes'
import SearchField from '~/components/atoms/SearchField.vue'
import FilePicker from '~/components/ui/FilePicker.vue'
import Input from '~/components/ui/Input.vue'
import Textarea from '~/components/ui/Textarea.vue'
import Button from '~/components/ui/Button.vue'
const props = defineProps<{ request: FinanceRequest; invoice?: SettlementInvoice }>()
const emit = defineEmits<{ pending: [busy: boolean]; saved: []; cancel: []; denied: [] }>()
const client = usePortal(),
  { session } = usePortalAuth(),
  config = useRuntimeConfig().public
const controller = new AbortController()
onScopeDispose(() => controller.abort())
const busy = ref(false),
  errorText = ref(''),
  search = ref(''),
  more = ref(false),
  confirmed = ref(false)
const claims = shallowRef<Awaited<ReturnType<typeof claimCandidates>>['items']>([])
const chosen = ref<AccountingClaim[]>([])
const sum = computed(() =>
  accountingAmount(chosen.value.reduce((n, item) => n + accountingCents(item.accepted_charge), 0n)),
)
const fields = reactive({ number: '', issued: '', due: '', amount: '', reason: '' })
const version = ref(''),
  file = shallowRef<File>()
let uploadId = '',
  attempt: Attempt | undefined,
  query = ''
const command = computed(() => registerCommand(fields, version.value, chosen.value, props.invoice))
watch(
  command,
  () => {
    confirmed.value = false
  },
  { flush: 'sync' },
)
function fail(error: unknown, message: string) {
  if (financeError(error) === 'denied') emit('denied')
  else errorText.value = message
}
function pending(value: boolean) {
  busy.value = value
  emit('pending', value)
}
async function load(append = false) {
  if (props.invoice || busy.value) return
  pending(true)
  errorText.value = ''
  try {
    if (!append) {
      query = search.value
      claims.value = []
      more.value = false
    }
    const page = await claimCandidates(props.request, query, claims.value.at(-1))
    const merged = claims.value.concat(page.items)
    if (new Set(merged.map((item) => item.claim_id)).size !== merged.length)
      throw new Error('duplicate_claim')
    claims.value = merged
    more.value = page.has_more
  } catch (error) {
    fail(error, 'Aufträge konnten nicht geladen werden.')
  } finally {
    pending(false)
  }
}
function includes(item: AccountingClaim) {
  return chosen.value.some((x) => x.claim_id === item.claim_id)
}
function selectable(item: AccountingClaim) {
  const first = chosen.value[0]
  return (
    !first ||
    (chosen.value.length < 50 &&
      first.currency === item.currency &&
      first.organisation_id === item.organisation_id)
  )
}
function toggle(item: AccountingClaim) {
  if (includes(item)) chosen.value = chosen.value.filter((x) => x.claim_id !== item.claim_id)
  else if (selectable(item)) chosen.value.push(item)
}
function metadataTemplate() {
  saveBlob(
    new Blob([JSON.stringify(invoiceMetadataTemplate, null, 2) + '\n'], { type: 'application/json' }),
    'luminovia-invoice-metadata.json',
  )
}
async function loadMetadata(file: File) {
  if (busy.value || props.invoice) return
  pending(true)
  errorText.value = ''
  try {
    const values = await readInvoiceMetadata(file)
    if (!controller.signal.aborted) {
      Object.assign(fields, values)
      confirmed.value = false
    }
  } catch {
    errorText.value = 'Ungültige Rechnungsdaten. Bitte die JSON-Vorlage verwenden (maximal 32 KiB).'
  } finally {
    pending(false)
  }
}
function select(pdf: File) {
  version.value = ''
  errorText.value = ''
  file.value = undefined
  if (!pdf.name.toLowerCase().endsWith('.pdf')) {
    errorText.value = 'Bitte eine PDF auswählen.'
    return
  }
  file.value = pdf
  uploadId = crypto.randomUUID()
}
async function upload() {
  if (!file.value || busy.value || !client || !session.value) return
  pending(true)
  errorText.value = ''
  try {
    await assertCustomerManager(props.request)
    const document = await uploadDocument(
      client,
      session.value,
      config,
      { scope: 'personal', kind: 'material' },
      file.value,
      uploadId,
      controller.signal,
    )
    version.value = document.current_version_id
  } catch (error) {
    fail(error, uploadFailure(error))
  } finally {
    pending(false)
  }
}
async function submit() {
  if (!command.value || !confirmed.value || busy.value) return
  pending(true)
  errorText.value = ''
  try {
    attempt = requestKey(command.value, attempt)
    await writeCustomer(props.request, command.value, attempt.key)
    emit('saved')
  } catch (error) {
    fail(error, 'Speicherung nicht bestätigt. Bitte Daten und Beleg prüfen.')
  } finally {
    pending(false)
  }
}
onMounted(() => load())
</script>
<template>
  <div class="space-y-4 text-sm">
    <h3 class="font-semibold">{{ invoice ? 'Gutschrift erfassen' : 'Kundenrechnung erfassen' }}</h3>
    <template v-if="!invoice">
      <details class="space-y-2 border-b pb-2">
        <summary class="cursor-pointer py-2">Rechnungsdaten aus JSON übernehmen</summary>
        <p>Die Auswahl ersetzt die Eingabefelder. Aufträge und PDF bitte separat prüfen.</p>
        <FilePicker
          label="Rechnungsdaten aus JSON"
          accept=".json,application/json"
          :disabled="busy"
          @select="loadMetadata"
        />
        <Button variant="link" @click="metadataTemplate">JSON-Vorlage herunterladen</Button>
      </details>
      <form class="flex flex-wrap gap-2" @submit.prevent="load()">
        <SearchField
          v-model="search"
          class="min-w-0 flex-1 basis-44"
          maxlength="100"
          placeholder="Aufträge suchen"
          label="Aufträge suchen"
          :disabled="busy"
        /><Button type="submit" variant="outline" :disabled="busy">Suchen</Button>
      </form>
      <p v-if="!busy && !claims.length">Keine offenen Aufträge gefunden.</p>
      <div class="grid max-h-60 gap-2 overflow-auto">
        <Button
          v-for="item in claims"
          :key="item.claim_id"
          class="h-auto whitespace-normal break-words py-2"
          :disabled="busy || (!includes(item) && !selectable(item))"
          :variant="includes(item) ? 'secondary' : 'outline'"
          :aria-pressed="includes(item)"
          @click="toggle(item)"
          >{{ includes(item) ? '✓ ' : '' }}{{ item.organisation_name }} · {{ item.title }} ·
          {{ money(item.accepted_charge, item.currency) }}</Button
        >
        <Button v-if="more" variant="outline" :disabled="busy" @click="load(true)"
          >Weitere Aufträge anzeigen</Button
        >
      </div>
      <p>{{ chosen.length }} von maximal 50 Aufträgen · Eine Firma und Währung</p>
      <div v-if="chosen[0]" class="space-y-1">
        <p>{{ chosen[0].organisation_name }} · Vereinbart {{ money(sum, chosen[0].currency) }}</p>
        <Button
          v-for="item in chosen"
          :key="item.claim_id"
          variant="ghost"
          class="whitespace-normal"
          :disabled="busy"
          @click="toggle(item)"
          >{{ item.title }} entfernen</Button
        >
        <Button variant="outline" :disabled="busy" @click="fields.amount = sum">Summe übernehmen</Button>
      </div>
    </template>
    <label class="grid gap-1"
      >{{ invoice ? 'Gutschriftnummer' : 'Rechnungsnummer'
      }}<Input v-model="fields.number" maxlength="80" :disabled="busy"
    /></label>
    <label class="grid gap-1"
      >Ausstellungsdatum<Input type="date" v-model="fields.issued" :disabled="busy"
    /></label>
    <label v-if="!invoice" class="grid gap-1"
      >Fälligkeit<Input type="date" v-model="fields.due" :disabled="busy"
    /></label>
    <label class="grid gap-1"
      >Betrag {{ invoice?.currency ?? chosen[0]?.currency
      }}<Input inputmode="decimal" placeholder="0,00" v-model="fields.amount" :disabled="busy"
    /></label>
    <label class="grid gap-1"
      >{{ invoice ? 'Grund' : 'Grund bei abweichendem Betrag' }} (mindestens 5 Zeichen)<Textarea
        v-model="fields.reason"
        maxlength="1000"
        :disabled="busy"
    /></label>
    <FilePicker label="PDF auswählen" accept=".pdf" :disabled="busy" @select="select" />
    <p v-if="file" class="break-words">{{ file.name }}</p>
    <Button v-if="!version" :disabled="busy || !file" variant="outline" @click="upload">PDF hochladen</Button>
    <p v-else role="status">PDF geprüft und gespeichert</p>
    <Button
      :aria-pressed="confirmed"
      :variant="confirmed ? 'secondary' : 'outline'"
      :disabled="busy || !command"
      class="whitespace-normal"
      @click="confirmed = !confirmed"
      >{{ confirmed ? '✓ ' : '' }}Ausgestellten Beleg und Angaben geprüft</Button
    >
    <p v-if="errorText" role="alert" class="text-destructive">{{ errorText }}</p>
    <div class="flex flex-wrap gap-2">
      <Button :disabled="busy || !confirmed || !command" @click="submit">{{
        invoice ? 'Gutschrift speichern' : 'Rechnung speichern'
      }}</Button><Button :disabled="busy" variant="ghost" @click="emit('cancel')">Abbrechen</Button>
    </div>
  </div>
</template>
