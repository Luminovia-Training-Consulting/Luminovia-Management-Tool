<script setup lang="ts">
import { computed, onMounted, onScopeDispose, ref, shallowRef, watch } from 'vue'
import { useRuntimeConfig } from '#app'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import { financeError, type FinanceMode, type FinanceError } from '~/lib/finance'
import { financeGuard, requestKey, type Attempt } from '~/lib/finance-actions'
import { sessionRequest } from '~/lib/order-request'
import { uploadDocument, uploadFailure } from '~/lib/document-upload'
import {
  readSeries,
  seriesCommand,
  sendSeries,
  type SeriesData,
  type SeriesForm,
  type SeriesAction,
} from '~/lib/finance-series'
import AsyncState from '~/components/molecules/AsyncState.vue'
import FinanceSeriesForm from '~/components/molecules/FinanceSeriesForm.vue'
import FinanceSeriesEntries from '~/components/organisms/FinanceSeriesEntries.vue'
import { safeRandomUuid } from '~/lib/random-uuid'

const props = defineProps<{ mode: FinanceMode; claim?: string; canSubmit: boolean }>()
const emit = defineEmits<{ close: []; saved: [message: string] }>()
const client = usePortal(),
  { session, permissions } = usePortalAuth(),
  config = useRuntimeConfig().public
const controller = new AbortController(),
  signal = controller.signal
onScopeDispose(() => controller.abort())
const state = shallowRef<SeriesData>(),
  form = ref<SeriesForm>(),
  confirmed = ref(false)
const busy = ref(false),
  failure = ref<FinanceError>(),
  errorText = ref('')
const file = shallowRef<File>()
let uploadId = '',
  attempt: Attempt | undefined
const labels: Record<SeriesAction, string> = {
  approve: 'Freigabe erteilen',
  revoke: 'Freigabe widerrufen',
  propose: 'Korrektur vorschlagen',
  acknowledge: 'Korrektur anerkennen',
  dispute: 'Korrektur beanstanden',
  withdraw: 'Korrektur zurückziehen',
  repayment: 'Rückzahlung erfassen',
  void: 'Rückzahlung stornieren',
  submit: 'Rechnung einreichen',
  exception: 'Ausnahmerechnung einreichen',
}
const statuses = {
  ready: 'Freigegeben',
  stale: 'Erneute Prüfung nötig',
  submitted: 'Eingereicht',
  approved: 'Genehmigt',
  paid: 'Bezahlt',
  revoked: 'Widerrufen',
  proposed: 'Vorgeschlagen',
  acknowledged: 'Anerkannt',
  disputed: 'Beanstandet',
  settled: 'Ausgeglichen',
  withdrawn: 'Zurückgezogen',
}
const rules = computed(() =>
  form.value?.action === 'approve'
    ? (state.value?.options ?? null)
    : form.value?.action === 'propose'
      ? (state.value?.adjustments.options ?? null)
      : null,
)
const isDocument = computed(() => form.value?.action === 'submit' || form.value?.action === 'exception')
const target = computed(() => {
  const id = form.value?.target
  return (
    state.value?.entries.find((row) => row.id === id) ??
    state.value?.exceptions.find((row) => row.id === id) ??
    state.value?.adjustments.entries.find(
      (row) => row.id === id || row.repayments.some((entry) => entry.id === id),
    )
  )
})
const command = computed(() => (state.value && form.value ? seriesCommand(state.value, form.value) : null))
watch(
  form,
  () => {
    confirmed.value = false
  },
  { deep: true, flush: 'sync' },
)
function context() {
  const auth = session.value
  if (!client || !auth || signal.aborted) throw new Error('session_changed')
  const ctx = { client, session: auth, permissions: permissions.value, signal }
  const request = (name: string, args: Record<string, unknown> = {}) =>
    sessionRequest(client, auth, name, args, signal)
  return { ctx, request }
}
async function load() {
  if (busy.value) return
  busy.value = true
  failure.value = undefined
  state.value = undefined
  try {
    const { ctx, request } = context()
    state.value = await readSeries(request, ctx.session.user.id, props.mode, props.claim)
  } catch (error) {
    if (!signal.aborted) failure.value = financeError(error)
  } finally {
    busy.value = false
  }
}
function select(action: SeriesAction, id = '') {
  file.value = undefined
  errorText.value = ''
  form.value = { action, target: id, contract: '', due: '', amount: '', note: '', number: '', document: '' }
  if (rules.value?.contracts.length === 1) form.value.contract = rules.value.contracts[0]!.id
}
function updateField(key: Exclude<keyof SeriesForm, 'action'>, value: string) {
  if (form.value) form.value[key] = value
}
function pick(pdf: File) {
  if (!form.value || busy.value) return
  form.value.document = ''
  file.value = pdf
  uploadId = safeRandomUuid()
}
async function upload() {
  if (!form.value || busy.value || !file.value || !props.canSubmit || !isDocument.value) return
  busy.value = true
  errorText.value = ''
  try {
    const { ctx } = context()
    await financeGuard(ctx, 'personal', true)
    const record = await uploadDocument(
      ctx.client,
      ctx.session,
      config,
      { scope: 'personal', kind: 'invoice' },
      file.value,
      uploadId,
      signal,
    )
    form.value.document = record.current_version_id
  } catch (error) {
    errorText.value = uploadFailure(error)
  } finally {
    busy.value = false
  }
}
async function submit() {
  if (!state.value || !form.value || !command.value || !confirmed.value || busy.value) return
  busy.value = true
  errorText.value = ''
  try {
    const { ctx, request } = context()
    await financeGuard(ctx, props.mode, isDocument.value)
    attempt = requestKey(command.value, attempt)
    await sendSeries(request, state.value, form.value, attempt.key)
    if (!signal.aborted) receipt.value = 'Änderung der Abrechnung bestätigt.'
  } catch (error) {
    if (financeError(error) === 'denied') failure.value = 'denied'
    else errorText.value = 'Änderung nicht bestätigt. Bitte Abrechnung aktualisieren und Beleg prüfen.'
  } finally {
    busy.value = false
  }
}
const receipt = ref('')
function close() {
  if (receipt.value) {
    emit('saved', receipt.value)
    return
  }
  if (!busy.value) emit('close')
}
onMounted(load)
</script>
<template>
  <UModal
    :open="true"
    title="Teil- und Schlussrechnungen"
    description="Rechnungsserie, Anteile und Fälligkeiten verwalten."
    :dismissible="!busy"
    :ui="{
      content: 'max-h-[min(92dvh,56rem)] w-[min(58rem,calc(100%-2rem))] max-w-none',
      body: 'min-h-0 flex-1 overflow-y-auto',
    }"
    @update:open="!$event && close()"
  >
    <template #body>
      <div v-if="receipt" class="space-y-3">
        <UAlert color="success" variant="soft" role="status" :title="receipt" />
        <UButton color="primary" variant="solid" class="rounded-full" @click="close">Fertig</UButton>
      </div>
      <AsyncState v-else-if="failure || !state" :state="failure ?? 'loading'" @retry="load" />
      <FinanceSeriesForm
        v-else-if="form"
        :form="form"
        :target="target"
        :earning-title="state.earning?.title"
        :rules="rules"
        :is-document="isDocument"
        :busy="busy"
        :file="file"
        :error-text="errorText"
        :confirmed="confirmed"
        :can-submit-command="!!command"
        :labels="labels"
        @update-field="updateField"
        @pick="pick"
        @upload="upload"
        @toggle-confirmed="confirmed = !confirmed"
        @submit="submit"
        @back="form = undefined"
      />
      <FinanceSeriesEntries
        v-else
        :state="state"
        :can-submit="canSubmit"
        :labels="labels"
        :statuses="statuses"
        @refresh="load"
        @select="select"
      />
    </template>
  </UModal>
</template>
