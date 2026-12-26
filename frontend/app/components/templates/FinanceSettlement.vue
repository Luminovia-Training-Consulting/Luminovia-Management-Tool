<script setup lang="ts">
import { useRuntimeConfig } from '#app'
import { computed, defineAsyncComponent, onMounted, onScopeDispose, ref, shallowRef, watch } from 'vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import FinanceSettlementJournalForm from '~/components/organisms/FinanceSettlementJournalForm.vue'
import FinanceSettlementSummary from '~/components/organisms/FinanceSettlementSummary.vue'
const FinanceRegister = defineAsyncComponent(() => import('~/components/templates/FinanceRegister.vue'))
const FinanceDocumentEngineDialog = defineAsyncComponent(
  () => import('~/components/templates/FinanceDocumentEngineDialog.vue'),
)
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import { downloadIntakePdf as downloadPinnedInvoicePdf, downloadVersion } from '~/lib/document-download'
import { financeError, type FinanceError } from '~/lib/finance'
import { requestKey, type Attempt } from '~/lib/finance-actions'
import {
  isoTodayOffset,
  parseEuroToCents,
  type FinanceEngineInvoiceSeed,
  type FinanceEngineTab,
} from '~/lib/finance-engine'
import type { CustomerCreditNote, CustomerSettlement, SettlementInvoice } from '~/lib/finance-ledger-schema'
import type { FinanceRequest } from '~/lib/finance-routes'
import {
  creditNotes,
  journalChoices,
  journalCommand,
  settlement,
  writeCustomer,
  type JournalInput,
} from '~/lib/finance-settlement'

const props = defineProps<{
  request: FinanceRequest
  invoice?: SettlementInvoice
  initial?: CustomerSettlement
  company: boolean
  manager: boolean
}>()
const emit = defineEmits<{ close: []; saved: []; denied: [] }>()
const client = usePortal()
const { session } = usePortalAuth()
const config = useRuntimeConfig().public
const controller = new AbortController()
onScopeDispose(() => controller.abort())

const busy = ref(false)
const failure = ref<FinanceError>()
const errorText = ref('')
const confirmed = ref(false)
const data = shallowRef<CustomerSettlement>()
const notes = shallowRef<CustomerCreditNote[]>([])
const more = ref(false)
const engineOpen = ref(false)
const engineTab = ref<FinanceEngineTab>('einvoice')
const manager = computed(() => props.manager && !props.company && (!props.invoice || data.value?.can_manage))
const register = ref(!props.invoice)
const input = ref<JournalInput>({ action: 'payment', target: '', reference: '', at: '', amount: '' })
const cash = computed(() => input.value.action === 'payment' || input.value.action === 'refund')
const engineSeed = computed<FinanceEngineInvoiceSeed | null>(() =>
  props.invoice && data.value
    ? {
        number: props.invoice.number,
        recipientName: props.invoice.organisation_name ?? '',
        currency: data.value.currency,
        amountCents:
          parseEuroToCents(data.value.outstanding_total) || parseEuroToCents(data.value.original_total) || 0,
        issuedOn: isoTodayOffset(0),
        dueOn: isoTodayOffset(-14),
      }
    : null,
)
const choices = computed(() =>
  props.invoice && data.value
    ? journalChoices(props.invoice, data.value, notes.value)[input.value.action]
    : [],
)
const command = computed(() =>
  props.invoice && data.value && manager.value
    ? journalCommand(props.invoice, data.value, notes.value, input.value)
    : null,
)

watch(
  () => input.value.action,
  () => {
    input.value = { action: input.value.action, target: '', reference: '', at: '', amount: '' }
    confirmed.value = false
  },
)
watch(
  command,
  () => {
    confirmed.value = false
  },
  { flush: 'sync' },
)

let initial = props.initial
let attempt: Attempt | undefined

async function load(append = false) {
  if (busy.value || !props.invoice) return
  busy.value = true
  failure.value = undefined
  errorText.value = ''
  try {
    if (!append) {
      notes.value = []
      data.value = initial ?? (await settlement(props.request, props.invoice, props.company))
      initial = undefined
    }
    if (manager.value) {
      const page = await creditNotes(props.request, props.invoice, notes.value.at(-1))
      const next = notes.value.concat(page.items)
      if (new Set(next.map((note) => note.id)).size !== next.length) throw new Error('duplicate_credit_note')
      notes.value = next
      more.value = page.has_more
    }
  } catch (error) {
    failure.value = financeError(error)
    data.value = undefined
    if (failure.value === 'denied') emit('denied')
  } finally {
    busy.value = false
  }
}

async function invoicePdf() {
  const pdf = data.value?.invoice_pdf
  if (!pdf || !manager.value || busy.value || !client || !session.value) return
  busy.value = true
  errorText.value = ''
  try {
    await downloadPinnedInvoicePdf({
      client,
      config,
      session: session.value,
      signal: controller.signal,
      documentId: pdf.document_id,
      versionId: pdf.document_version_id,
      name: 'Rechnung-' + props.invoice?.number + '.pdf',
    })
  } catch {
    errorText.value = 'PDF konnte nicht geladen werden.'
  } finally {
    busy.value = false
  }
}

async function pdf(note: CustomerCreditNote) {
  if (!client || !session.value || !manager.value || busy.value) return
  busy.value = true
  errorText.value = ''
  try {
    await downloadVersion({
      client,
      config,
      session: session.value,
      signal: controller.signal,
      documentId: note.document_id,
      versionId: note.document_version_id,
      sha256: note.document_sha256,
      name: 'Gutschrift-' + note.reference + '.pdf',
    })
  } catch {
    errorText.value = 'Gutschrift konnte nicht abgerufen werden.'
  } finally {
    busy.value = false
  }
}

async function submit() {
  if (!command.value || !confirmed.value || busy.value) return
  busy.value = true
  errorText.value = ''
  try {
    attempt = requestKey(command.value, attempt)
    await writeCustomer(props.request, command.value, attempt.key)
    emit('saved')
  } catch (error) {
    if (financeError(error) === 'denied') emit('denied')
    else
      errorText.value = 'Buchung nicht bestätigt. Bitte prüfen und mit identischen Angaben erneut versuchen.'
  } finally {
    busy.value = false
  }
}

function close() {
  if (!busy.value && !engineOpen.value) emit('close')
}

function openEngine(tab: FinanceEngineTab) {
  engineTab.value = tab
  engineOpen.value = true
}

function cancelRegister() {
  if (props.invoice) register.value = false
  else close()
}

onMounted(() => load())
</script>

<template>
  <UModal
    :open="true"
    :title="invoice ? 'Abrechnung · ' + invoice.number : 'Neue Kundenrechnung'"
    description="Positionen, Beträge und Abrechnungsstatus bearbeiten."
    :dismissible="!busy && !engineOpen"
    :ui="{
      content: 'max-h-[min(92dvh,56rem)] w-[min(56rem,calc(100%-2rem))] max-w-none',
      body: 'min-h-0 flex-1 overflow-y-auto',
    }"
    @update:open="!$event && close()"
  >
    <template #body>
      <FinanceRegister
        v-if="manager && register"
        :request="request"
        :invoice="invoice"
        @pending="busy = $event"
        @cancel="cancelRegister"
        @saved="emit('saved')"
        @denied="emit('denied')"
      />
      <AsyncState v-else-if="failure || !data" :state="failure ?? 'loading'" @retry="load()" />
      <div v-else class="space-y-4 break-words text-sm">
        <FinanceSettlementSummary
          :invoice="invoice"
          :data="data"
          :notes="notes"
          :more="more"
          :manager="Boolean(manager)"
          :show-invoice-pdf="Boolean(data.invoice_pdf)"
          :busy="busy"
          @invoice-pdf="invoicePdf"
          @note-pdf="pdf"
          @load-more="load(true)"
          @open-register="register = true"
        />
        <div v-if="invoice" class="flex flex-wrap gap-2">
          <UButton
            color="neutral"
            variant="outline"
            size="sm"
            icon="i-lucide-file-code-2"
            class="rounded-full"
            :disabled="busy"
            @click="openEngine('einvoice')"
          >
            E-Rechnung / Mahnung
          </UButton>
          <UButton
            color="neutral"
            variant="ghost"
            size="sm"
            icon="i-lucide-bell-ring"
            class="rounded-full"
            :disabled="busy"
            @click="openEngine('dunning')"
          >
            Mahnung (§ 288 BGB)
          </UButton>
        </div>
        <FinanceSettlementJournalForm
          v-if="manager"
          v-model:input="input"
          v-model:confirmed="confirmed"
          :currency="data.currency"
          :cash="cash"
          :choices="choices"
          :can-submit="Boolean(command)"
          :busy="busy"
          :error-text="errorText"
          @submit="submit"
        />
      </div>
    </template>
  </UModal>
  <FinanceDocumentEngineDialog
    v-if="engineOpen"
    v-model:open="engineOpen"
    :initial-tab="engineTab"
    :initial-invoice="engineSeed"
  />
</template>
