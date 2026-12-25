<script setup lang="ts">
import { useRuntimeConfig } from '#app'
import { computed, defineAsyncComponent, onMounted, onScopeDispose, ref, shallowRef } from 'vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
const FinanceInvoiceEditor = defineAsyncComponent(
  () => import('~/components/organisms/FinanceInvoiceEditor.vue'),
)
const PermanentDeletionDialog = defineAsyncComponent(
  () => import('~/components/templates/PermanentDeletionDialog.vue'),
)
import FinanceInvoiceReview from '~/components/organisms/FinanceInvoiceReview.vue'
import { useDirtyGuard } from '~/composables/useDirtyGuard'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import { deletionAccess, type DeletionContext } from '~/lib/entity-removal'
import { financeError, type FinanceMode, type FinanceInvoice, type FinanceError } from '~/lib/finance'
import {
  invoiceChoices,
  financeGuard,
  submitInvoice,
  saveLabels,
  requestKey,
  submission,
  currentInvoice,
  reviewInvoice,
  paymentRequest,
  recordPayment,
  type Attempt,
  type FinanceContext,
  type InvoiceDraft,
  type InvoicePDF,
} from '~/lib/finance-actions'
import { uploadDocument, uploadFailure } from '~/lib/document-upload'
import { downloadDocument } from '~/lib/document-download'
import type { Earning } from '~/lib/finance-details'
import { safeRandomUuid } from '~/lib/random-uuid'

const props = defineProps<{ mode: FinanceMode; invoiceId?: string; claim?: string }>()
const emit = defineEmits<{ close: []; saved: [message: string] }>()
const client = usePortal()
const { session, permissions, authenticated } = usePortalAuth()
const config = useRuntimeConfig().public
const controller = new AbortController()
const { signal } = controller
const owner = session.value
const choices = shallowRef<Earning[]>([])
const record = shallowRef<FinanceInvoice>()
const file = shallowRef<File>()
const pdf = shallowRef<InvoicePDF>()
const failure = ref<FinanceError | 'loading' | undefined>('loading')
const error = ref('')
const busy = ref(false)
const uploading = ref(false)
const canDeleteInvoice = ref(false)
const deletingOpen = ref(false)
const deletionCtx = shallowRef<DeletionContext>()
const submitted = ref(false)
const initialClaimId = ref('')
const now = new Date()
const initialIssued = new Date(now.getTime() - now.getTimezoneOffset() * 60000).toISOString().slice(0, 10)
const draft = ref<InvoiceDraft>({
  claims: [],
  number: '',
  issued: initialIssued,
  due: '',
})
const isDirty = computed(() => {
  if (submitted.value || props.invoiceId) return false
  const claimsDirty = initialClaimId.value
    ? draft.value.claims.length !== 1 || draft.value.claims[0] !== initialClaimId.value
    : draft.value.claims.length > 0
  return (
    claimsDirty ||
    draft.value.number.trim().length > 0 ||
    draft.value.issued !== initialIssued ||
    draft.value.due.length > 0 ||
    Boolean(file.value) ||
    Boolean(pdf.value)
  )
})
useDirtyGuard(isDirty)
let uploadKey = ''
let attempt: Attempt | undefined
function context(): FinanceContext {
  if (
    !client ||
    !authenticated.value ||
    !owner ||
    session.value?.access_token !== owner.access_token ||
    session.value?.user.id !== owner.user.id
  )
    throw new Error('session_changed')
  return { client, session: owner, permissions: permissions.value, signal }
}
async function load() {
  failure.value = 'loading'
  canDeleteInvoice.value = false
  deletionCtx.value = undefined
  try {
    const ctx = context()
    if (props.invoiceId) {
      record.value = await currentInvoice(ctx, props.mode, props.invoiceId)
      if (props.mode === 'staff' && !signal.aborted) {
        try {
          const access = await deletionAccess({ client: ctx.client, session: ctx.session, signal })
          if (!signal.aborted && access.can_admin && access.kinds.includes('invoice')) {
            canDeleteInvoice.value = true
            deletionCtx.value = { client: ctx.client, session: ctx.session, signal }
          }
        } catch {
          canDeleteInvoice.value = false
        }
      }
    } else {
      if (props.mode !== 'personal') throw new Error('session_changed')
      choices.value = await invoiceChoices(ctx)
      if (props.claim && choices.value.some((item) => item.claim_id === props.claim)) {
        draft.value.claims = [props.claim]
        initialClaimId.value = props.claim
      }
    }
    if (!signal.aborted) failure.value = undefined
  } catch (reason) {
    if (!signal.aborted) failure.value = financeError(reason)
  }
}
function pick(selected: File) {
  if (busy.value) return
  pdf.value = undefined
  file.value = selected
  error.value = ''
  uploadKey = safeRandomUuid()
}
function requestClose() {
  if (busy.value) return
  if (
    isDirty.value &&
    typeof window !== 'undefined' &&
    typeof window.confirm === 'function' &&
    !window.confirm('Es gibt ungespeicherte Änderungen. Möchten Sie dieses Formular wirklich schließen?')
  ) {
    return
  }
  emit('close')
}
async function perform(action: (ctx: FinanceContext) => Promise<string | void>) {
  if (busy.value || failure.value || signal.aborted) return
  busy.value = true
  error.value = ''
  try {
    const message = await action(context())
    if (!signal.aborted && message) {
      submitted.value = true
      emit('saved', message)
    }
  } catch (reason) {
    if (signal.aborted) return
    if (financeError(reason) === 'denied') failure.value = 'denied'
    else if (uploading.value) error.value = uploadFailure(reason)
    else if (reason instanceof Error && reason.message === 'invoice_changed')
      error.value = 'Die Angaben haben sich geändert. Bitte öffne die Rechnung neu.'
    else if (reason instanceof Error && reason.message === 'payment_invalid')
      error.value =
        'Prüfe Betrag und Zahlungszeitpunkt. Der Betrag darf den offenen Saldo nicht überschreiten.'
    else error.value = 'Vorgang nicht bestätigt. Bitte prüfe den aktuellen Stand vor einem erneuten Versuch.'
  } finally {
    busy.value = uploading.value = false
  }
}
function upload() {
  const selected = file.value
  if (!selected || busy.value) return
  void perform(async (ctx) => {
    uploading.value = true
    await financeGuard(ctx, 'personal', true)
    const result = await uploadDocument(
      ctx.client,
      ctx.session,
      config,
      { scope: 'personal', kind: 'invoice' },
      selected,
      uploadKey,
      signal,
    )
    if (!signal.aborted)
      pdf.value = { version: result.current_version_id, owner: result.owner_id, name: selected.name }
  })
}
function submit() {
  const document = pdf.value
  if (!document || props.invoiceId || props.mode !== 'personal') return
  void perform(async (ctx) => {
    const values = { ...draft.value, claims: [...draft.value.claims] }
    attempt = requestKey(submission(values, document, ctx.session.user.id), attempt)
    await submitInvoice(ctx, values, document, choices.value, attempt)
    return 'Rechnung ' + values.number.trim() + ' eingereicht.'
  })
}
function review(status: string, note: string) {
  const item = record.value
  if (!item || props.mode !== 'staff') return
  void perform(async (ctx) => {
    await reviewInvoice(ctx, item, status, note)
    return 'Entscheidung für Rechnung ' + item.number + ' gespeichert.'
  })
}
function pay(amount: string, at: string, reference: string) {
  const item = record.value
  if (!item || props.mode !== 'staff') return
  void perform(async (ctx) => {
    attempt = requestKey(paymentRequest(item, amount, at, reference), attempt)
    await recordPayment(ctx, item, amount, at, reference, attempt)
    return 'Zahlung für Rechnung ' + item.number + ' erfasst.'
  })
}
function labels(value: string) {
  const current = record.value
  if (!current) return
  void perform(async (ctx) => {
    await saveLabels(ctx, props.mode, current, value)
    return 'Schlagwörter gespeichert.'
  })
}
function download() {
  const item = record.value
  if (!item?.document_id || !item.document_version_id) return
  const documentId = item.document_id,
    expectedVersionId = item.document_version_id
  void perform(async (ctx) => {
    const latest = await currentInvoice(ctx, props.mode, item.id)
    if (
      latest.document_id !== documentId ||
      latest.document_version_id !== expectedVersionId ||
      latest.user_id !== item.user_id
    )
      throw new Error('invoice_changed')
    await downloadDocument({
      client: ctx.client,
      session: ctx.session,
      signal,
      config,
      documentId,
      expectedVersionId,
      ownerId: item.user_id,
    })
  })
}
onMounted(load)
onScopeDispose(() => controller.abort())
</script>
<template>
  <UModal
    :open="true"
    :title="!invoiceId ? 'Rechnung einreichen' : mode === 'staff' ? 'Rechnung prüfen' : 'Rechnungsdetails'"
    description="Rechnungsdaten, Belege und Prüfstatus verwalten."
    :dismissible="!busy"
    :ui="{
      content: 'max-h-[min(92dvh,56rem)] w-[calc(100%-2rem)] sm:max-w-[56rem]',
      body: 'overflow-y-auto overscroll-contain',
    }"
    @update:open="!$event && requestClose()"
  >
    <template #body>
      <AsyncState v-if="failure" :state="failure" @retry="load" />
      <FinanceInvoiceReview
        v-else-if="record"
        :record="record"
        :staff="mode === 'staff'"
        :busy="busy"
        @labels="labels"
        @review="review"
        @pay="pay"
        @download="download"
      />
      <FinanceInvoiceEditor
        v-else
        v-model="draft"
        :choices="choices"
        :selected="file?.name"
        :pdf="pdf"
        :busy="busy"
        :uploading="uploading"
        @pick="pick"
        @upload="upload"
        @submit="submit"
      />
      <div v-if="record && canDeleteInvoice" class="mt-4 border-t border-hairline/80 pt-4">
        <UButton
          color="neutral"
          variant="outline"
          class="rounded-full text-danger"
          :disabled="busy"
          @click="deletingOpen = true"
        >
          Rechnung endgültig löschen
        </UButton>
      </div>
      <UAlert
        v-if="busy"
        color="info"
        variant="soft"
        role="status"
        class="mt-4"
        description="Vorgang läuft …"
      />
      <UAlert v-if="error" color="error" variant="soft" role="alert" class="mt-4" :description="error" />
      <PermanentDeletionDialog
        v-if="record && deletionCtx && deletingOpen"
        :open="deletingOpen"
        :ctx="deletionCtx"
        kind="invoice"
        :target-id="record.id"
        :target-label="record.number"
        @update:open="deletingOpen = $event"
        @deleted="emit('saved', 'Rechnung ' + record.number + ' endgültig gelöscht.')"
      />
    </template>
  </UModal>
</template>
