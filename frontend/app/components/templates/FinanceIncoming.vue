<script setup lang="ts">
import { ref, shallowRef, onMounted, onScopeDispose } from 'vue'
import { useRuntimeConfig } from '#app'
import { z } from 'zod'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import { downloadIntakePdf } from '~/lib/document-download'
import { requestKey, type Attempt } from '~/lib/finance-actions'
import { financeError, invoiceDate, type FinanceError, money } from '~/lib/finance'
import { intakeDecisionAllowed, reviewIntake } from '~/lib/finance-ledger'
import {
  intakePageSchema,
  intakeStatuses,
  type IntakeRow,
  type IntakeDecision,
  type IntakeCursor,
} from '~/lib/finance-ledger-schema'
import type { FinanceRequest } from '~/lib/finance-routes'
import ExportButton from '~/components/atoms/ExportButton.vue'
import InfiniteSentinel from '~/components/atoms/InfiniteSentinel.vue'
import Alert from '~/components/ui/Alert.vue'
import Badge from '~/components/ui/Badge.vue'
import Select from '~/components/ui/Select.vue'
import Button from '~/components/ui/Button.vue'
import Textarea from '~/components/ui/Textarea.vue'
import Card from '~/components/ui/Card.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
const props = defineProps<{ request: FinanceRequest }>()
const client = usePortal(),
  { session } = usePortalAuth(),
  config = useRuntimeConfig().public
const controller = new AbortController()
onScopeDispose(() => controller.abort())
const busy = ref(false),
  failure = ref<FinanceError>()
const filterOptions = ['all', ...intakeStatuses] as const
type IntakeFilter = (typeof filterOptions)[number]
const status = ref<IntakeFilter>('pending')
const labels: Record<IntakeFilter, string> = {
  all: 'Alle',
  pending: 'Offen',
  approved: 'Freigegeben',
  rejected: 'Abgelehnt',
}
const rows = shallowRef<IntakeRow[]>([]),
  cursor = ref<IntakeCursor | null>(null)
const message = ref(''),
  errorText = ref(''),
  selected = ref(''),
  reason = ref(''),
  confirmed = ref(false)
let attempt: Attempt | undefined
function reset(id = '') {
  selected.value = id
  confirmed.value = false
  reason.value = ''
  errorText.value = ''
}
async function load(append = false) {
  if (busy.value) return
  busy.value = true
  failure.value = undefined
  message.value = ''
  reset()
  if (!append) {
    rows.value = []
    cursor.value = null
  }
  try {
    const access = z
      .object({ can_review_company_invoice_intakes: z.boolean() })
      .parse(await props.request('accounting_access'))
    if (!access.can_review_company_invoice_intakes) {
      failure.value = 'denied'
      return
    }
    const page = intakePageSchema.parse(
      await props.request('company_invoice_intakes', {
        p_organisation_id: null,
        p_status: status.value === 'all' ? null : status.value,
        p_before_submitted_at: cursor.value?.submitted_at ?? null,
        p_before_id: cursor.value?.id ?? null,
      }),
    )
    const merged = rows.value.concat(page.items)
    if (
      new Set(merged.map((row) => row.id)).size !== merged.length ||
      (status.value !== 'all' && merged.some((row) => row.status !== status.value)) ||
      (page.next_cursor && page.next_cursor.id === cursor.value?.id)
    )
      throw new Error('intake_scope_mismatch')
    rows.value = merged
    cursor.value = page.next_cursor
  } catch (error) {
    failure.value = financeError(error)
    rows.value = []
  } finally {
    busy.value = false
  }
}
function switchStatus(value?: string) {
  const next = filterOptions.find((item) => item === value)
  if (!next || busy.value) return
  status.value = next
  void load()
}
async function pdf(row: IntakeRow) {
  if (!client || !session.value || !row.document_id || !row.document_version_id || busy.value) return
  busy.value = true
  errorText.value = ''
  try {
    await downloadIntakePdf({
      client,
      config,
      session: session.value,
      signal: controller.signal,
      documentId: row.document_id,
      versionId: row.document_version_id,
      name: row.pdf_name || 'Rechnung.pdf',
    })
  } catch {
    errorText.value = 'Die eingereichte Datei konnte nicht geladen werden.'
  } finally {
    busy.value = false
  }
}
async function decide(row: IntakeRow, action: IntakeDecision) {
  if (
    busy.value ||
    selected.value !== row.id ||
    !intakeDecisionAllowed(row, action, reason.value, confirmed.value)
  )
    return
  busy.value = true
  message.value = ''
  errorText.value = ''
  try {
    attempt = requestKey([row.id, row.version, action, reason.value.trim()], attempt)
    const updated = await reviewIntake(props.request, row, action, reason.value, confirmed.value, attempt.key)
    rows.value =
      status.value === 'all'
        ? rows.value.map((item) => (item.id === row.id ? updated : item))
        : rows.value.filter((item) => item.id !== row.id)
    reset()
    message.value =
      action === 'approve' ? 'Die Rechnung wurde im Rechnungsbuch erfasst.' : 'Die Rechnung wurde abgelehnt.'
  } catch (error) {
    if (financeError(error) === 'denied') {
      failure.value = 'denied'
      rows.value = []
    } else {
      reset()
      errorText.value = 'Entscheidung nicht bestätigt. Bitte vor einer erneuten Prüfung aktualisieren.'
    }
  } finally {
    busy.value = false
  }
}
onMounted(() => load())
</script>
<template>
  <section class="space-y-4" aria-label="Eingangsprüfung">
    <Card accent="peach" class="rounded-2xl p-4">
      <div class="flex flex-wrap items-center justify-between gap-3">
        <h3 class="flex-1 font-display text-lg font-semibold tracking-tight">Eingangsprüfung</h3>
        <Select
          class="max-w-52"
          :model-value="status"
          @update:model-value="switchStatus"
          aria-label="Prüfstatus"
          :disabled="busy"
          ><option v-for="item in filterOptions" :key="item" :value="item">
            {{ labels[item] }}
          </option></Select
        >
        <Button variant="tinted" shape="pill" :disabled="busy" @click="load()">Aktualisieren</Button>
      </div>
    </Card>
    <AsyncState v-if="failure" :state="failure" @retry="load()" />
    <template v-else>
      <Alert v-if="message" tone="success">{{ message }}</Alert>
      <Alert v-if="errorText" tone="destructive">{{ errorText }}</Alert>
      <Card
        v-for="row in rows"
        :key="row.id"
        accent="peach"
        class="list-row-virtual space-y-3 rounded-2xl wrap-anywhere"
      >
        <div class="flex flex-wrap items-center gap-2">
          <h3 class="font-display font-semibold tracking-tight">
            {{ row.organisation_name }} · {{ row.number }}
          </h3>
          <Badge
            :variant="
              row.status === 'approved' ? 'success' : row.status === 'rejected' ? 'destructive' : 'warning'
            "
          >
            {{ labels[row.status] }}
          </Badge>
        </div>
        <p class="text-sm text-muted-foreground">
          {{ invoiceDate(row.issued_on) }} · Fällig {{ invoiceDate(row.due_on) }}
        </p>
        <p class="tabular-nums">
          Rechnung {{ money(row.total_amount, row.currency) }} · Vereinbart
          {{ money(row.accepted_amount, row.currency) }}
        </p>
        <p v-if="row.difference_reason">Abweichung · {{ row.difference_reason }}</p>
        <p v-if="row.review_reason">Prüfung · {{ row.review_reason }}</p>
        <ul
          v-if="row.agreements.length"
          class="divide-y divide-hairline/80 rounded-xl border border-hairline/80 bg-surface-muted/40 px-3 text-sm"
        >
          <li v-for="line in row.agreements" :key="line.claim_id" class="py-2 tabular-nums">
            {{ line.title }} · {{ money(line.accepted_charge, row.currency) }}
          </li>
        </ul>
        <div class="flex flex-wrap gap-2">
          <ExportButton
            v-if="row.document_id && row.document_version_id"
            format="pdf"
            class="rounded-full"
            :disabled="busy"
            @click="pdf(row)"
            >Eingereichte PDF</ExportButton
          >
          <Button
            v-if="row.status === 'pending' && selected !== row.id"
            shape="pill"
            :disabled="busy"
            @click="reset(row.id)"
            >Rechnung prüfen</Button
          >
        </div>
        <div v-if="selected === row.id" class="space-y-3 border-t border-hairline/80 pt-3">
          <label class="grid gap-1 text-sm font-medium"
            >Begründung (bei Ablehnung oder Abweichung mindestens 5 Zeichen)<Textarea
              v-model="reason"
              maxlength="1000"
              :disabled="busy"
          /></label>
          <Button
            :aria-pressed="confirmed"
            :disabled="busy || !row.document_version_id"
            :variant="confirmed ? 'tinted' : 'outline'"
            shape="pill"
            class="whitespace-normal"
            @click="confirmed = !confirmed"
            >{{ confirmed ? 'Bestätigt · ' : '' }}PDF und Betrag geprüft</Button
          >
          <div class="flex flex-wrap gap-2">
            <Button
              shape="pill"
              :disabled="busy || !intakeDecisionAllowed(row, 'approve', reason, confirmed)"
              @click="decide(row, 'approve')"
              >Rechnung freigeben</Button
            >
            <Button
              shape="pill"
              :disabled="busy || !intakeDecisionAllowed(row, 'reject', reason, confirmed)"
              variant="destructive"
              @click="decide(row, 'reject')"
              >Rechnung ablehnen</Button
            >
            <Button shape="pill" variant="ghost" :disabled="busy" @click="reset()">Abbrechen</Button>
          </div>
        </div>
      </Card>
      <AsyncState v-if="!rows.length && !cursor" :state="busy ? 'loading' : 'empty'" />
      <InfiniteSentinel v-if="cursor && !busy" @visible="load(true)" />
    </template>
  </section>
</template>
