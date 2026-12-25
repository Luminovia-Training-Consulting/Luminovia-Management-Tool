<script setup lang="ts">
import ExportButton from '~/components/atoms/ExportButton.vue'
import { INTAKE_STATUS_LABELS } from '~/composables/finance/useFinanceIncoming'
import { invoiceDate, money } from '~/lib/finance'
import { intakeDecisionAllowed } from '~/lib/finance-ledger'
import type { IntakeDecision, IntakeRow } from '~/lib/finance-ledger-schema'
import { portalCardClass } from '~/lib/tones'

const reason = defineModel<string>('reason', { required: true })
const confirmed = defineModel<boolean>('confirmed', { required: true })

defineProps<{
  row: IntakeRow
  isChecked: boolean
  isSelected: boolean
  copied: boolean
  busy: boolean
  previewBusy: boolean
}>()

const emit = defineEmits<{
  toggleSelect: [checked: boolean]
  copy: []
  preview: []
  downloadPdf: []
  select: []
  cancel: []
  decide: [action: IntakeDecision]
}>()
</script>

<template>
  <UCard
    :class="[portalCardClass({ accent: 'peach' }), 'list-row-virtual rounded-2xl wrap-anywhere']"
    :ui="{ body: 'space-y-3 p-5' }"
  >
    <div class="flex flex-wrap items-center gap-2">
      <UCheckbox
        :model-value="isChecked"
        :disabled="busy"
        :aria-label="'Eingangsrechnung ' + row.number + ' auswählen'"
        @update:model-value="emit('toggleSelect', $event === true)"
      />
      <h3 class="font-display font-semibold tracking-tight">
        {{ row.organisation_name }} · {{ row.number }}
      </h3>
      <UButton
        type="button"
        color="neutral"
        variant="ghost"
        size="sm"
        square
        :icon="copied ? 'i-lucide-check' : 'i-lucide-copy'"
        class="size-7 min-h-0 rounded-full p-0"
        :aria-label="'Rechnungsnummer ' + row.number + ' kopieren'"
        @click="emit('copy')"
      />
      <UBadge
        :color="row.status === 'approved' ? 'success' : row.status === 'rejected' ? 'error' : 'warning'"
        variant="soft"
      >
        {{ INTAKE_STATUS_LABELS[row.status] }}
      </UBadge>
    </div>
    <p class="text-sm text-muted">{{ invoiceDate(row.issued_on) }} · Fällig {{ invoiceDate(row.due_on) }}</p>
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
      <UButton
        v-if="row.document_id && row.document_version_id"
        color="neutral"
        variant="outline"
        icon="i-lucide-eye"
        class="rounded-full"
        :disabled="busy || previewBusy"
        @click="emit('preview')"
      >
        PDF-Vorschau
      </UButton>
      <ExportButton
        v-if="row.document_id && row.document_version_id"
        format="pdf"
        class="rounded-full"
        :disabled="busy"
        @click="emit('downloadPdf')"
      >
        Eingereichte PDF
      </ExportButton>
      <UButton
        v-if="row.status === 'pending' && !isSelected"
        color="primary"
        variant="solid"
        class="rounded-full"
        :disabled="busy"
        @click="emit('select')"
      >
        Rechnung prüfen
      </UButton>
    </div>
    <div v-if="isSelected" class="space-y-3 border-t border-hairline/80 pt-3">
      <label class="grid gap-1 text-sm font-medium">
        Begründung (bei Ablehnung oder Abweichung mindestens 5 Zeichen)
        <UTextarea v-model="reason" maxlength="1000" :disabled="busy" />
      </label>
      <UButton
        :aria-pressed="confirmed"
        :disabled="busy || !row.document_version_id"
        :color="confirmed ? 'primary' : 'neutral'"
        :variant="confirmed ? 'soft' : 'outline'"
        :class="['rounded-full whitespace-normal', confirmed && 'ring-1 ring-inset ring-primary/25']"
        @click="confirmed = !confirmed"
      >
        {{ confirmed ? 'Bestätigt · ' : '' }}PDF und Betrag geprüft
      </UButton>
      <div class="flex flex-wrap gap-2">
        <UButton
          color="primary"
          variant="solid"
          class="rounded-full"
          :disabled="busy || !intakeDecisionAllowed(row, 'approve', reason, confirmed)"
          @click="emit('decide', 'approve')"
        >
          Rechnung freigeben
        </UButton>
        <UButton
          color="error"
          variant="solid"
          class="rounded-full"
          :disabled="busy || !intakeDecisionAllowed(row, 'reject', reason, confirmed)"
          @click="emit('decide', 'reject')"
        >
          Rechnung ablehnen
        </UButton>
        <UButton
          color="neutral"
          variant="ghost"
          class="rounded-full"
          :disabled="busy"
          @click="emit('cancel')"
        >
          Abbrechen
        </UButton>
      </div>
    </div>
  </UCard>
</template>
