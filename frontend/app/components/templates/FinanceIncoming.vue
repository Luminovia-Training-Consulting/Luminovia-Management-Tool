<script setup lang="ts">
import { computed, onScopeDispose, ref, shallowRef } from 'vue'
import { useRuntimeConfig } from '#app'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import {
  INTAKE_SORT_ITEMS,
  INTAKE_STATUS_ITEMS,
  useFinanceIncoming,
} from '~/composables/finance/useFinanceIncoming'
import { abortSignalAny, abortSignalTimeout } from '~/lib/abort-signal'
import { documentEndpoint, downloadIntakePdf } from '~/lib/document-download'
import { money } from '~/lib/finance'
import type { IntakeRow } from '~/lib/finance-ledger-schema'
import type { FinanceRequest } from '~/lib/finance-routes'
import { portalCardClass } from '~/lib/tones'
import InfiniteSentinel from '~/components/atoms/InfiniteSentinel.vue'
import SearchField from '~/components/atoms/SearchField.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import BulkSelectionBar from '~/components/molecules/BulkSelectionBar.vue'
import FinanceExportMenu from '~/components/molecules/FinanceExportMenu.vue'
import FinanceIncomingCard from '~/components/organisms/FinanceIncomingCard.vue'
import FinanceIncomingModals from '~/components/organisms/FinanceIncomingModals.vue'

const props = defineProps<{ request: FinanceRequest }>()
const client = usePortal()
const { session } = usePortalAuth()
const config = useRuntimeConfig().public
const controller = new AbortController()
let previewController: AbortController | undefined

const previewOpen = ref(false)
const previewRow = shallowRef<IntakeRow | null>(null)
const previewTitle = ref('')
const previewUrl = ref('')
const previewError = ref('')
const previewBusy = ref(false)

onScopeDispose(() => {
  controller.abort()
  previewController?.abort()
  if (previewUrl.value) URL.revokeObjectURL(previewUrl.value)
})

const {
  busy,
  failure,
  status,
  onlyDifferences,
  search,
  sortBy,
  cursor,
  message,
  errorText,
  selected,
  reason,
  confirmed,
  selectedSet,
  bulkOpen,
  bulkAction,
  bulkReason,
  bulkConfirmed,
  copiedId,
  filteredRows,
  selectedAllRows,
  selectedPendingRows,
  selectedTotals,
  canConfirmBulk,
  copyNumber,
  reset,
  toggleSelect,
  selectAllLoaded,
  clearSelection,
  load,
  switchStatus,
  decide,
  openBulkReview,
  confirmBulk,
  onExportSelect,
} = useFinanceIncoming({
  request: () => props.request,
  userId: computed(() => session.value?.user.id),
  signal: controller.signal,
})

async function openPreview(row: IntakeRow) {
  if (!client || !session.value || !row.document_id || !row.document_version_id) return
  previewController?.abort()
  const ctrl = new AbortController()
  previewController = ctrl
  if (previewUrl.value) {
    URL.revokeObjectURL(previewUrl.value)
    previewUrl.value = ''
  }
  previewRow.value = row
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
      signal: abortSignalAny([ctrl.signal, controller.signal, abortSignalTimeout(120_000)]),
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
      if (!ctrl.signal.aborted) previewError.value = 'Die Datei ist keine gültige PDF-Vorschau.'
      return
    }
    if (!ctrl.signal.aborted && !controller.signal.aborted) {
      previewUrl.value = URL.createObjectURL(bytes.slice(0, bytes.size, 'application/pdf'))
    }
  } catch {
    if (!ctrl.signal.aborted && !controller.signal.aborted) {
      previewError.value = 'Die PDF-Vorschau konnte nicht geladen werden.'
    }
  } finally {
    if (previewController === ctrl) {
      previewController = undefined
      if (!ctrl.signal.aborted) previewBusy.value = false
    }
  }
}

function closePreview(open: boolean) {
  previewOpen.value = open
  if (!open) {
    previewController?.abort()
    previewController = undefined
    previewBusy.value = false
    previewRow.value = null
    if (previewUrl.value) {
      URL.revokeObjectURL(previewUrl.value)
      previewUrl.value = ''
    }
  }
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
</script>
<template>
  <section class="space-y-4" aria-label="Eingangsprüfung">
    <UCard :class="[portalCardClass({ accent: 'peach' }), 'rounded-2xl']" :ui="{ body: 'space-y-3 p-4' }">
      <div class="flex flex-wrap items-center justify-between gap-3">
        <h3 class="flex-1 font-display text-lg font-semibold tracking-tight">Eingangsprüfung</h3>
        <SearchField
          v-model="search"
          class="min-w-44 flex-1 basis-52"
          label="Eingangsrechnungen suchen"
          placeholder="Kunde oder Rechnungsnummer"
          maxlength="120"
        />
        <USelect
          class="max-w-52"
          :model-value="status"
          :items="INTAKE_STATUS_ITEMS"
          value-key="value"
          label-key="label"
          aria-label="Prüfstatus"
          :disabled="busy"
          @update:model-value="switchStatus"
        />
        <USelect
          v-model="sortBy"
          :items="INTAKE_SORT_ITEMS"
          value-key="value"
          label-key="label"
          class="max-w-44"
          aria-label="Sortierung"
          :disabled="busy"
        />
        <UButton
          type="button"
          size="sm"
          :disabled="busy"
          :aria-pressed="onlyDifferences"
          :color="onlyDifferences ? 'primary' : 'neutral'"
          :variant="onlyDifferences ? 'soft' : 'outline'"
          :class="['rounded-full', onlyDifferences && 'ring-1 ring-inset ring-primary/25']"
          @click="onlyDifferences = !onlyDifferences"
        >
          Nur Abweichungen
        </UButton>
        <FinanceExportMenu
          :options="['csv', 'datev', 'json']"
          :label="selectedAllRows.length ? `Exportieren (${selectedAllRows.length})` : 'Exportieren'"
          :disabled="!filteredRows.length"
          @select="onExportSelect"
        />
        <UButton
          color="primary"
          variant="soft"
          class="rounded-full ring-1 ring-inset ring-primary/25"
          :disabled="busy"
          @click="load(false, true)"
        >
          Aktualisieren
        </UButton>
      </div>
      <div
        v-if="filteredRows.length"
        class="flex flex-wrap items-center gap-2 border-t border-hairline/80 pt-2.5"
      >
        <UCheckbox
          :model-value="filteredRows.length > 0 && selectedAllRows.length === filteredRows.length"
          :disabled="busy"
          :label="`Alle auswählen (${filteredRows.length})`"
          @update:model-value="$event === true ? selectAllLoaded() : clearSelection()"
        />
      </div>
    </UCard>
    <BulkSelectionBar
      :count="selectedAllRows.length"
      :total="filteredRows.length"
      :busy="busy"
      @select-all="selectAllLoaded"
      @clear="clearSelection"
    >
      <template v-if="selectedTotals.length">
        <UBadge
          v-for="sum in selectedTotals"
          :key="sum.currency"
          color="neutral"
          variant="outline"
          class="tabular-nums"
        >
          {{ sum.currency }} · Rechnungsbetrag {{ money(sum.invoiced, sum.currency) }} · Vereinbart
          {{ money(sum.accepted, sum.currency) }} · Differenz {{ money(sum.difference, sum.currency) }}
        </UBadge>
      </template>
      <template #actions>
        <UButton
          v-if="selectedPendingRows.length"
          size="sm"
          color="primary"
          variant="solid"
          class="rounded-full"
          :disabled="busy"
          @click="openBulkReview('approve')"
        >
          Freigeben ({{ selectedPendingRows.length }})
        </UButton>
        <UButton
          v-if="selectedPendingRows.length"
          size="sm"
          color="error"
          variant="solid"
          class="rounded-full"
          :disabled="busy"
          @click="openBulkReview('reject')"
        >
          Ablehnen ({{ selectedPendingRows.length }})
        </UButton>
      </template>
    </BulkSelectionBar>
    <AsyncState v-if="failure" :state="failure" @retry="load()" />
    <template v-else>
      <UAlert v-if="message" color="success" variant="soft" role="status" :title="message" />
      <UAlert v-if="errorText" color="error" variant="soft" role="alert" :title="errorText" />
      <FinanceIncomingCard
        v-for="row in filteredRows"
        :key="row.id"
        v-model:reason="reason"
        v-model:confirmed="confirmed"
        :row="row"
        :is-checked="selectedSet.has(row.id)"
        :is-selected="selected === row.id"
        :copied="copiedId === row.id"
        :busy="busy"
        :preview-busy="previewBusy"
        @toggle-select="(checked) => toggleSelect(row.id, checked)"
        @copy="copyNumber(row)"
        @preview="openPreview(row)"
        @download-pdf="pdf(row)"
        @select="reset(row.id)"
        @cancel="reset()"
        @decide="(action) => decide(row, action)"
      />
      <AsyncState v-if="!filteredRows.length && !cursor" :state="busy ? 'loading' : 'empty'" />
      <InfiniteSentinel v-if="cursor && !busy" @visible="load(true)" />
    </template>
    <FinanceIncomingModals
      v-model:bulk-open="bulkOpen"
      v-model:bulk-reason="bulkReason"
      v-model:bulk-confirmed="bulkConfirmed"
      :bulk-action="bulkAction"
      :selected-pending-count="selectedPendingRows.length"
      :can-confirm-bulk="canConfirmBulk"
      :busy="busy"
      :preview-open="previewOpen"
      :preview-row="previewRow"
      :preview-title="previewTitle"
      :preview-url="previewUrl"
      :preview-error="previewError"
      :preview-busy="previewBusy"
      @confirm-bulk="confirmBulk"
      @close-preview="closePreview"
      @download-pdf="pdf"
    />
  </section>
</template>
