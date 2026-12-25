<script setup lang="ts">
import { useRuntimeConfig } from '#app'
import { computed, onMounted, onScopeDispose, reactive, ref, shallowRef, watch } from 'vue'
import { invoiceMetadataTemplate, readInvoiceMetadata } from '../../../shared/finance/invoice-metadata'
import PortalFilePicker from '~/components/atoms/PortalFilePicker.vue'
import FinanceClaimSelector from '~/components/organisms/FinanceClaimSelector.vue'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import { saveBlob } from '~/lib/document-download'
import { uploadDocument, uploadFailure } from '~/lib/document-upload'
import { financeError } from '~/lib/finance'
import { requestKey, type Attempt } from '~/lib/finance-actions'
import {
  accountingAmount,
  accountingCents,
  type AccountingClaim,
  type SettlementInvoice,
} from '~/lib/finance-ledger-schema'
import type { FinanceRequest } from '~/lib/finance-routes'
import {
  assertCustomerManager,
  claimCandidates,
  registerCommand,
  writeCustomer,
} from '~/lib/finance-settlement'
import { safeRandomUuid } from '~/lib/random-uuid'

const props = defineProps<{ request: FinanceRequest; invoice?: SettlementInvoice }>()
const emit = defineEmits<{ pending: [busy: boolean]; saved: []; cancel: []; denied: [] }>()
const client = usePortal()
const { session } = usePortalAuth()
const config = useRuntimeConfig().public
const controller = new AbortController()
onScopeDispose(() => controller.abort())

const busy = ref(false)
const errorText = ref('')
const search = ref('')
const more = ref(false)
const confirmed = ref(false)
const claims = shallowRef<Awaited<ReturnType<typeof claimCandidates>>['items']>([])
const chosen = shallowRef<AccountingClaim[]>([])
const sum = computed(() =>
  accountingAmount(chosen.value.reduce((n, item) => n + accountingCents(item.accepted_charge), 0n)),
)
const fields = reactive({ number: '', issued: '', due: '', amount: '', reason: '' })
const version = ref('')
const file = shallowRef<File>()
let uploadId = ''
let attempt: Attempt | undefined
let query = ''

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
function toggle(item: AccountingClaim) {
  const exists = chosen.value.some((x) => x.claim_id === item.claim_id)
  if (exists) {
    chosen.value = chosen.value.filter((x) => x.claim_id !== item.claim_id)
    return
  }
  const first = chosen.value[0]
  if (
    !first ||
    (chosen.value.length < 50 &&
      first.currency === item.currency &&
      first.organisation_id === item.organisation_id)
  ) {
    chosen.value = [...chosen.value, item]
  }
}
function metadataTemplate() {
  saveBlob(
    new Blob([JSON.stringify(invoiceMetadataTemplate, null, 2) + '\n'], { type: 'application/json' }),
    'luminovia-invoice-metadata.json',
  )
}
async function loadMetadata(selectedFile: File) {
  if (busy.value || props.invoice) return
  pending(true)
  errorText.value = ''
  try {
    const values = await readInvoiceMetadata(selectedFile)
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
  uploadId = safeRandomUuid()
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
    <h3 class="font-display text-lg font-semibold tracking-tight">
      {{ invoice ? 'Gutschrift erfassen' : 'Kundenrechnung erfassen' }}
    </h3>
    <FinanceClaimSelector
      v-if="!invoice"
      v-model:search="search"
      :claims="claims"
      :chosen="chosen"
      :sum="sum"
      :more="more"
      :busy="busy"
      @load-metadata="loadMetadata"
      @metadata-template="metadataTemplate"
      @search="load()"
      @load-more="load(true)"
      @toggle="toggle"
      @adopt-sum="fields.amount = sum"
    />
    <label class="grid gap-1 font-medium">
      {{ invoice ? 'Gutschriftnummer' : 'Rechnungsnummer' }}
      <UInput v-model="fields.number" maxlength="80" :disabled="busy" />
    </label>
    <label class="grid gap-1 font-medium">
      Ausstellungsdatum
      <UInput v-model="fields.issued" type="date" :disabled="busy" />
    </label>
    <label v-if="!invoice" class="grid gap-1 font-medium">
      Fälligkeit
      <UInput v-model="fields.due" type="date" :disabled="busy" />
    </label>
    <label class="grid gap-1 font-medium">
      Betrag {{ invoice?.currency ?? chosen[0]?.currency }}
      <UInput v-model="fields.amount" inputmode="decimal" placeholder="0,00" :disabled="busy" />
    </label>
    <label class="grid gap-1 font-medium">
      {{ invoice ? 'Grund' : 'Grund bei abweichendem Betrag' }} (mindestens 5 Zeichen)
      <UTextarea v-model="fields.reason" maxlength="1000" :disabled="busy" />
    </label>
    <PortalFilePicker label="PDF auswählen" accept=".pdf" :disabled="busy" @select="select" />
    <p v-if="file" class="text-muted wrap-anywhere">{{ file.name }}</p>
    <UButton
      v-if="!version"
      :disabled="busy || !file"
      color="primary"
      variant="soft"
      class="rounded-full ring-1 ring-inset ring-primary/25"
      @click="upload"
    >
      PDF hochladen
    </UButton>
    <UAlert v-else color="success" variant="soft" role="status" title="PDF geprüft und gespeichert" />
    <UButton
      :aria-pressed="confirmed"
      :color="confirmed ? 'primary' : 'neutral'"
      :variant="confirmed ? 'soft' : 'outline'"
      :class="['rounded-full whitespace-normal', confirmed && 'ring-1 ring-inset ring-primary/25']"
      :disabled="busy || !command"
      @click="confirmed = !confirmed"
    >
      {{ confirmed ? '✓ ' : '' }}Ausgestellten Beleg und Angaben geprüft
    </UButton>
    <UAlert v-if="errorText" color="error" variant="soft" role="alert" :title="errorText" />
    <div class="flex flex-wrap gap-2">
      <UButton
        color="primary"
        variant="solid"
        class="rounded-full"
        :disabled="busy || !confirmed || !command"
        @click="submit"
      >
        {{ invoice ? 'Gutschrift speichern' : 'Rechnung speichern' }}
      </UButton>
      <UButton color="neutral" variant="ghost" class="rounded-full" :disabled="busy" @click="emit('cancel')">
        Abbrechen
      </UButton>
    </div>
  </div>
</template>
