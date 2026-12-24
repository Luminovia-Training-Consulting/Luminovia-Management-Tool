<script setup lang="ts">
import { computed, ref, shallowRef, onMounted, onScopeDispose, watch } from 'vue'
import { useRuntimeConfig } from '#app'
import { Eye } from 'lucide-vue-next'
import { z } from 'zod'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import { downloadCsv } from '~/lib/csv-export'
import { documentEndpoint, downloadIntakePdf } from '~/lib/document-download'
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
import SearchField from '~/components/atoms/SearchField.vue'
import Alert from '~/components/ui/Alert.vue'
import Badge from '~/components/ui/Badge.vue'
import Checkbox from '~/components/ui/Checkbox.vue'
import Dialog from '~/components/ui/Dialog.vue'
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
onScopeDispose(() => {
  controller.abort()
  if (previewUrl.value) URL.revokeObjectURL(previewUrl.value)
})
const busy = ref(false),
  failure = ref<FinanceError>()
const filterOptions = ['all', ...intakeStatuses] as const
type IntakeFilter = (typeof filterOptions)[number]
const status = ref<IntakeFilter>('pending')
const search = ref('')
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
const selectedIds = shallowRef<string[]>([])
const selectedSet = computed(() => new Set(selectedIds.value))
const bulkOpen = ref(false)
const bulkAction = ref<IntakeDecision>('approve')
const bulkReason = ref('')
const bulkConfirmed = ref(false)
const previewOpen = ref(false)
const previewTitle = ref('')
const previewUrl = ref('')
const previewError = ref('')
const previewBusy = ref(false)
let attempt: Attempt | undefined

const filteredRows = computed(() => {
  const term = search.value.trim().toLocaleLowerCase('de')
  if (!term) return rows.value
  return rows.value.filter((row) =>
    [row.organisation_name, row.number, row.difference_reason ?? '', row.review_reason ?? '']
      .join(' ')
      .toLocaleLowerCase('de')
      .includes(term),
  )
})
const pendingRows = computed(() =>
  filteredRows.value.filter((row) => row.status === 'pending' && Boolean(row.document_version_id)),
)
const selectedPendingRows = computed(() => pendingRows.value.filter((row) => selectedSet.value.has(row.id)))

watch(rows, (next) => {
  const valid = new Set(next.filter((row) => row.status === 'pending').map((row) => row.id))
  selectedIds.value = selectedIds.value.filter((id) => valid.has(id))
})

function reset(id = '') {
  selected.value = id
  confirmed.value = false
  reason.value = ''
  errorText.value = ''
}
function toggleSelect(id: string, checked: boolean) {
  const next = new Set(selectedIds.value)
  if (checked) next.add(id)
  else next.delete(id)
  selectedIds.value = [...next]
}
function selectAllPending() {
  selectedIds.value = pendingRows.value.map((row) => row.id)
}
function clearSelection() {
  selectedIds.value = []
}
function exportRowsCsv() {
  const targets = selectedPendingRows.value.length ? selectedPendingRows.value : filteredRows.value
  if (!targets.length) return
  downloadCsv(
    'luminovia-eingangspruefung.csv',
    [
      'Unternehmen',
      'Rechnungsnummer',
      'Status',
      'Ausgestellt',
      'Fällig',
      'Währung',
      'Rechnungsbetrag',
      'Vereinbarter Betrag',
      'Abweichung',
      'Prüfvermerk',
    ],
    targets.map((row) => [
      row.organisation_name,
      row.number,
      labels[row.status],
      row.issued_on,
      row.due_on,
      row.currency,
      row.total_amount,
      row.accepted_amount,
      row.difference_reason ?? '',
      row.review_reason ?? '',
    ]),
  )
}
async function openPreview(row: IntakeRow) {
  if (!client || !session.value || !row.document_id || !row.document_version_id || previewBusy.value) return
  if (previewUrl.value) {
    URL.revokeObjectURL(previewUrl.value)
    previewUrl.value = ''
  }
  previewTitle.value = `${row.organisation_name} · ${row.number}`
  previewError.value = ''
  previewBusy.value = true
  previewOpen.value = true
  try {
    const endpoint = documentEndpoint(config.supabaseUrl)
    const response = await fetch(endpoint, {
      method: 'POST',
      cache: 'no-store',
      credentials: 'omit',
      redirect: 'error',
      signal: AbortSignal.any([controller.signal, AbortSignal.timeout(120_000)]),
      headers: {
        'Content-Type': 'application/json',
        apikey: config.supabasePublishableKey,
        Authorization: 'Bearer ' + session.value.access_token,
      },
      body: JSON.stringify({
        action: 'download',
        id: row.document_id,
        version_id: row.document_version_id,
      }),
    })
    if (!response.ok) throw new Error('HTTP ' + response.status)
    const bytes = await response.blob()
    const header = await bytes.slice(0, 5).text()
    if (header !== '%PDF-') {
      previewError.value = 'Die Datei ist keine gültige PDF-Vorschau.'
      return
    }
    if (typeof navigator !== 'undefined' && navigator.pdfViewerEnabled === false) {
      previewError.value =
        'Dein Browser unterstützt keine eingebettete PDF-Vorschau. Bitte lade die Datei herunter.'
      return
    }
    if (!controller.signal.aborted) {
      previewUrl.value = URL.createObjectURL(bytes.slice(0, bytes.size, 'application/pdf'))
    }
  } catch {
    if (!controller.signal.aborted) {
      previewError.value = 'Die PDF-Vorschau konnte nicht geladen werden.'
    }
  } finally {
    if (!controller.signal.aborted) previewBusy.value = false
  }
}
function closePreview(open: boolean) {
  previewOpen.value = open
  if (!open && previewUrl.value) {
    URL.revokeObjectURL(previewUrl.value)
    previewUrl.value = ''
  }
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
    selectedIds.value = []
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
function openBulkReview(action: IntakeDecision) {
  if (!selectedPendingRows.value.length || busy.value) return
  bulkAction.value = action
  bulkReason.value = ''
  bulkConfirmed.value = false
  bulkOpen.value = true
}
const canConfirmBulk = computed(() => {
  if (busy.value || !bulkConfirmed.value || !selectedPendingRows.value.length) return false
  if (bulkAction.value === 'reject' && bulkReason.value.trim().length < 5) return false
  return true
})
async function confirmBulk() {
  if (!canConfirmBulk.value) return
  const targets = [...selectedPendingRows.value]
  const action = bulkAction.value
  const text = bulkReason.value.trim()
  bulkOpen.value = false
  busy.value = true
  message.value = ''
  errorText.value = ''
  let ok = 0
  let skipped = 0
  const failed: string[] = []
  const resolved = new Map<string, IntakeRow>()
  try {
    for (const row of targets) {
      if (controller.signal.aborted) break
      if (!intakeDecisionAllowed(row, action, text, true)) {
        skipped++
        continue
      }
      try {
        const updated = await reviewIntake(props.request, row, action, text, true, crypto.randomUUID())
        resolved.set(row.id, updated)
        ok++
      } catch (error) {
        if (financeError(error) === 'denied') {
          failure.value = 'denied'
          rows.value = []
          return
        }
        failed.push(row.number)
      }
    }
    if (resolved.size) {
      rows.value =
        status.value === 'all'
          ? rows.value.map((item) => resolved.get(item.id) ?? item)
          : rows.value.filter((item) => !resolved.has(item.id))
    }
    if (ok > 0) {
      const suffix = skipped ? ` (${skipped} übersprungen)` : ''
      message.value =
        action === 'approve'
          ? `${ok} Rechnung(en) freigegeben${suffix}.`
          : `${ok} Rechnung(en) abgelehnt${suffix}.`
    } else if (skipped) {
      errorText.value = `${skipped} Rechnung(en) übersprungen (z. B. Begründung bei Abweichung nötig).`
    }
    if (failed.length) {
      errorText.value = `Nicht verarbeitet: ${failed.join(', ')}.`
    }
  } finally {
    busy.value = false
  }
}
onMounted(() => load())
</script>
<template>
  <section class="space-y-4" aria-label="Eingangsprüfung">
    <Card accent="peach" class="space-y-3 rounded-2xl p-4">
      <div class="flex flex-wrap items-center justify-between gap-3">
        <h3 class="flex-1 font-display text-lg font-semibold tracking-tight">Eingangsprüfung</h3>
        <SearchField
          v-model="search"
          class="min-w-44 flex-1 basis-52"
          label="Eingangsrechnungen suchen"
          placeholder="Kunde oder Rechnungsnummer"
          maxlength="120"
        />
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
        <ExportButton
          format="csv"
          class="rounded-full"
          :disabled="!filteredRows.length"
          @click="exportRowsCsv"
        >
          {{ selectedPendingRows.length ? `CSV (${selectedPendingRows.length})` : 'CSV' }}
        </ExportButton>
        <Button variant="tinted" shape="pill" :disabled="busy" @click="load()">Aktualisieren</Button>
      </div>
      <div
        v-if="pendingRows.length"
        class="flex flex-wrap items-center gap-2 border-t border-hairline/80 pt-3 text-sm"
      >
        <Badge variant="outline" class="tabular-nums">{{ selectedPendingRows.length }} ausgewählt</Badge>
        <Button size="sm" variant="outline" shape="pill" :disabled="busy" @click="selectAllPending">
          Alle offenen auswählen ({{ pendingRows.length }})
        </Button>
        <Button
          v-if="selectedPendingRows.length"
          size="sm"
          variant="ghost"
          shape="pill"
          :disabled="busy"
          @click="clearSelection"
        >
          Auswahl aufheben
        </Button>
        <Button
          v-if="selectedPendingRows.length"
          size="sm"
          shape="pill"
          :disabled="busy"
          @click="openBulkReview('approve')"
        >
          Freigeben ({{ selectedPendingRows.length }})
        </Button>
        <Button
          v-if="selectedPendingRows.length"
          size="sm"
          variant="destructive"
          shape="pill"
          :disabled="busy"
          @click="openBulkReview('reject')"
        >
          Ablehnen ({{ selectedPendingRows.length }})
        </Button>
      </div>
    </Card>
    <AsyncState v-if="failure" :state="failure" @retry="load()" />
    <template v-else>
      <Alert v-if="message" tone="success">{{ message }}</Alert>
      <Alert v-if="errorText" tone="destructive">{{ errorText }}</Alert>
      <Card
        v-for="row in filteredRows"
        :key="row.id"
        accent="peach"
        class="list-row-virtual space-y-3 rounded-2xl wrap-anywhere"
      >
        <div class="flex flex-wrap items-center gap-2">
          <Checkbox
            v-if="row.status === 'pending' && row.document_version_id"
            :model-value="selectedSet.has(row.id)"
            :disabled="busy"
            :aria-label="'Eingangsrechnung ' + row.number + ' auswählen'"
            @update:model-value="toggleSelect(row.id, $event)"
          />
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
          <Button
            v-if="row.document_id && row.document_version_id"
            variant="outline"
            shape="pill"
            :disabled="busy || previewBusy"
            @click="openPreview(row)"
          >
            <Eye aria-hidden="true" />PDF-Vorschau
          </Button>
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
      <AsyncState v-if="!filteredRows.length && !cursor" :state="busy ? 'loading' : 'empty'" />
      <InfiniteSentinel v-if="cursor && !busy" @visible="load(true)" />
    </template>

    <Dialog
      :open="bulkOpen"
      :title="bulkAction === 'approve' ? 'Eingangsrechnungen freigeben' : 'Eingangsrechnungen ablehnen'"
      :description="`${selectedPendingRows.length} ausgewählte Eingangsrechnung(en)`"
      @update:open="!busy && (bulkOpen = $event)"
    >
      <div class="grid gap-3 text-sm">
        <label class="grid gap-1 font-medium">
          Begründung (bei Ablehnung oder Abweichung mindestens 5 Zeichen)
          <Textarea v-model="bulkReason" maxlength="1000" :disabled="busy" />
        </label>
        <Checkbox v-model="bulkConfirmed" :disabled="busy">
          PDF und Beträge der ausgewählten Rechnungen geprüft
        </Checkbox>
      </div>
      <template #footer>
        <div class="flex flex-wrap justify-end gap-2">
          <Button variant="outline" shape="pill" :disabled="busy" @click="bulkOpen = false">Abbrechen</Button>
          <Button
            :variant="bulkAction === 'reject' ? 'destructive' : 'default'"
            shape="pill"
            :disabled="!canConfirmBulk"
            @click="confirmBulk"
          >
            {{ bulkAction === 'approve' ? 'Jetzt freigeben' : 'Jetzt ablehnen' }}
          </Button>
        </div>
      </template>
    </Dialog>

    <Dialog
      :open="previewOpen"
      :title="previewTitle || 'PDF-Vorschau'"
      class="max-h-[min(92dvh,56rem)] w-[min(72rem,calc(100%-2rem))]"
      @update:open="closePreview"
    >
      <div class="grid gap-3">
        <Alert v-if="previewError" tone="destructive">{{ previewError }}</Alert>
        <p v-else-if="previewBusy" role="status" class="py-12 text-center text-sm text-muted-foreground">
          PDF-Vorschau wird geladen …
        </p>
        <!-- Omit sandbox because browsers disable their native PDF viewer inside sandboxed iframes; only verified %PDF- blobs reach this frame. -->
        <iframe
          v-else-if="previewUrl"
          :src="previewUrl"
          :title="previewTitle"
          referrerpolicy="no-referrer"
          class="h-[72dvh] w-full rounded-xl border border-hairline bg-card"
        />
      </div>
      <template #footer>
        <div class="flex justify-end">
          <Button @click="closePreview(false)">Schließen</Button>
        </div>
      </template>
    </Dialog>
  </section>
</template>
