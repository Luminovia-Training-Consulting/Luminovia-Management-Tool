<script setup lang="ts">
import AsyncState from '~/components/molecules/AsyncState.vue'
import { invoiceDate, money } from '~/lib/finance'
import type { SeriesAction, SeriesData } from '~/lib/finance-series'
import { portalCardClass } from '~/lib/tones'

type SeriesStatus =
  | SeriesData['entries'][number]['state']
  | SeriesData['adjustments']['entries'][number]['state']

defineProps<{
  state: SeriesData
  canSubmit: boolean
  labels: Record<SeriesAction, string>
  statuses: Record<SeriesStatus, string>
}>()
const emit = defineEmits<{
  refresh: []
  select: [action: SeriesAction, id?: string]
}>()

function statusColor(status: SeriesStatus): 'success' | 'error' | 'info' | 'neutral' | 'warning' {
  if (status === 'paid' || status === 'settled' || status === 'acknowledged') return 'success'
  if (status === 'disputed' || status === 'revoked') return 'error'
  if (status === 'approved' || status === 'ready') return 'info'
  if (status === 'withdrawn') return 'neutral'
  return 'warning'
}
</script>
<template>
  <div class="space-y-3 text-sm wrap-anywhere">
    <UButton color="primary" variant="soft" class="rounded-full" @click="emit('refresh')"
      >Aktualisieren</UButton
    >
    <template v-if="state.options">
      <div class="space-y-2">
        <h3 class="font-display font-semibold tracking-tight">
          {{ state.earning?.title }} · {{ state.earning?.lecturer_name }}
        </h3>
        <p class="tabular-nums text-muted-foreground">
          Obergrenze {{ money(state.options.ceiling, state.options.currency) }} · Angerechnet
          {{ money(state.options.credited, state.options.currency) }}
        </p>
        <div class="flex flex-wrap gap-2">
          <UButton
            v-if="state.options.contracts.length && (state.options.can_interim || state.options.can_final)"
            class="rounded-full"
            @click="emit('select', 'approve')"
            >{{ state.options.can_interim ? 'Teilrechnung' : 'Schlussrechnung' }} freigeben</UButton
          >
          <UButton
            v-if="state.canCorrect && state.adjustments.options?.can_propose"
            color="primary"
            variant="soft"
            class="rounded-full"
            @click="emit('select', 'propose')"
            >{{ labels.propose }}</UButton
          >
        </div>
      </div>
    </template>
    <AsyncState
      v-if="
        !state.options &&
        !state.entries.length &&
        !state.adjustments.entries.length &&
        !state.exceptions.length
      "
      state="empty"
    />
    <UCard
      v-for="entry in state.entries"
      :key="entry.id"
      :class="portalCardClass({ accent: 'mint' })"
      :ui="{ body: 'space-y-2' }"
    >
      <div class="flex flex-wrap items-center gap-2">
        <h3 class="font-display font-semibold tracking-tight">
          {{ entry.title }} · {{ entry.kind === 'interim' ? 'Teilrechnung' : 'Schlussrechnung' }}
        </h3>
        <UBadge :color="statusColor(entry.state)" variant="subtle">{{ statuses[entry.state] }}</UBadge>
      </div>
      <p class="text-muted-foreground">Vertrag {{ entry.contract_version }} · {{ entry.invoice_number }}</p>
      <p class="tabular-nums">
        {{ money(entry.gross_amount, entry.currency) }} abzüglich
        {{ money(entry.credit_amount, entry.currency) }} · Fällig {{ invoiceDate(entry.due_on) }}
      </p>
      <strong class="tabular-nums">{{ money(entry.amount, entry.currency) }}</strong>
      <p>{{ entry.note }}</p>
      <p v-for="credit in entry.credits" :key="credit.payment_id" class="tabular-nums">
        {{ credit.invoice_number }} · {{ money(credit.amount, entry.currency) }}
      </p>
      <div class="flex flex-wrap gap-2">
        <UButton
          v-if="!state.staff && canSubmit && entry.state === 'ready'"
          class="rounded-full"
          @click="emit('select', 'submit', entry.id)"
          >{{ labels.submit }}</UButton
        >
        <UButton
          v-if="state.staff && (entry.state === 'ready' || entry.state === 'stale')"
          color="primary"
          variant="soft"
          class="rounded-full"
          @click="emit('select', 'revoke', entry.id)"
          >{{ labels.revoke }}</UButton
        >
      </div>
    </UCard>
    <UCard
      v-for="entry in state.exceptions"
      :key="entry.id"
      :class="portalCardClass({ accent: 'peach' })"
      :ui="{ body: 'space-y-2' }"
    >
      <h3 class="font-display font-semibold tracking-tight">{{ entry.title }} · Ausnahme</h3>
      <p class="tabular-nums">
        {{ money(entry.amount, entry.currency) }} · Fällig {{ invoiceDate(entry.due_on) }} · Vertrag
        {{ entry.contract_version }}
      </p>
      <UButton v-if="canSubmit" class="rounded-full" @click="emit('select', 'exception', entry.id)">{{
        labels.exception
      }}</UButton>
    </UCard>
    <UCard
      v-for="entry in state.adjustments.entries"
      :key="entry.id"
      :class="portalCardClass({ accent: 'yellow' })"
      :ui="{ body: 'space-y-2' }"
    >
      <div class="flex flex-wrap items-center gap-2">
        <h3 class="font-display font-semibold tracking-tight">{{ entry.title }} · Korrektur</h3>
        <UBadge :color="statusColor(entry.state)" variant="subtle">{{ statuses[entry.state] }}</UBadge>
      </div>
      <p class="text-muted-foreground">
        Fällig {{ invoiceDate(entry.due_on) }} · Vertrag {{ entry.contract_version }}
      </p>
      <p class="tabular-nums">
        Geprüft {{ money(entry.reviewed_total, entry.currency) }} · Angerechnet
        {{ money(entry.credited, entry.currency) }} · Saldo {{ money(entry.balance, entry.currency) }}
      </p>
      <p class="tabular-nums">
        Zurückgezahlt {{ money(entry.repaid, entry.currency) }} · Offen
        {{ money(entry.outstanding, entry.currency) }}
      </p>
      <p>{{ entry.note }}</p>
      <p v-if="entry.dispute_note">{{ entry.dispute_note }}</p>
      <p v-if="entry.withdrawal_note">{{ entry.withdrawal_note }}</p>
      <p v-for="credit in entry.credits" :key="credit.payment_id" class="tabular-nums">
        {{ credit.invoice_number }} · {{ money(credit.amount, entry.currency) }}
      </p>
      <div
        v-for="payment in entry.repayments"
        :key="payment.id"
        class="space-y-1.5 border-t border-hairline/80 pt-2"
      >
        <p class="tabular-nums">
          {{ invoiceDate(payment.received_on) }} · {{ money(payment.amount, entry.currency) }} ·
          {{ payment.reference }}
        </p>
        <p v-if="payment.voided_at" class="text-muted-foreground">Storniert · {{ payment.void_note }}</p>
        <UButton
          v-else-if="state.canCorrect"
          color="primary"
          variant="soft"
          class="rounded-full"
          size="sm"
          @click="emit('select', 'void', payment.id)"
          >{{ labels.void }}</UButton
        >
      </div>
      <div class="flex flex-wrap gap-2">
        <template v-if="!state.staff && entry.state === 'proposed'"
          ><UButton class="rounded-full" @click="emit('select', 'acknowledge', entry.id)">{{
            labels.acknowledge
          }}</UButton
          ><UButton
            color="primary"
            variant="soft"
            class="rounded-full"
            @click="emit('select', 'dispute', entry.id)"
            >{{ labels.dispute }}</UButton
          ></template
        >
        <UButton
          v-if="state.canCorrect && entry.state === 'acknowledged'"
          class="rounded-full"
          @click="emit('select', 'repayment', entry.id)"
          >{{ labels.repayment }}</UButton
        >
        <UButton
          v-if="state.canCorrect && entry.state !== 'withdrawn' && !entry.repaid"
          color="primary"
          variant="soft"
          class="rounded-full"
          @click="emit('select', 'withdraw', entry.id)"
          >{{ labels.withdraw }}</UButton
        >
      </div>
    </UCard>
  </div>
</template>
