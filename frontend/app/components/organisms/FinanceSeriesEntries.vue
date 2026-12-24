<script setup lang="ts">
import AsyncState from '~/components/molecules/AsyncState.vue'
import Badge from '~/components/ui/Badge.vue'
import Button from '~/components/ui/Button.vue'
import Card from '~/components/ui/Card.vue'
import { invoiceDate, money } from '~/lib/finance'
import type { SeriesAction, SeriesData } from '~/lib/finance-series'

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

function statusVariant(status: SeriesStatus) {
  if (status === 'paid' || status === 'settled' || status === 'acknowledged') return 'success'
  if (status === 'disputed' || status === 'revoked') return 'destructive'
  if (status === 'approved' || status === 'ready') return 'info'
  if (status === 'withdrawn') return 'neutral'
  return 'warning'
}
</script>
<template>
  <div class="space-y-3 text-sm wrap-anywhere">
    <Button variant="tinted" shape="pill" @click="emit('refresh')">Aktualisieren</Button>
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
          <Button
            v-if="state.options.contracts.length && (state.options.can_interim || state.options.can_final)"
            shape="pill"
            @click="emit('select', 'approve')"
            >{{ state.options.can_interim ? 'Teilrechnung' : 'Schlussrechnung' }} freigeben</Button
          >
          <Button
            v-if="state.canCorrect && state.adjustments.options?.can_propose"
            variant="tinted"
            shape="pill"
            @click="emit('select', 'propose')"
            >{{ labels.propose }}</Button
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
    <Card v-for="entry in state.entries" :key="entry.id" accent="mint" class="space-y-2 rounded-2xl">
      <div class="flex flex-wrap items-center gap-2">
        <h3 class="font-display font-semibold tracking-tight">
          {{ entry.title }} · {{ entry.kind === 'interim' ? 'Teilrechnung' : 'Schlussrechnung' }}
        </h3>
        <Badge :variant="statusVariant(entry.state)">{{ statuses[entry.state] }}</Badge>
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
        <Button
          v-if="!state.staff && canSubmit && entry.state === 'ready'"
          shape="pill"
          @click="emit('select', 'submit', entry.id)"
          >{{ labels.submit }}</Button
        >
        <Button
          v-if="state.staff && (entry.state === 'ready' || entry.state === 'stale')"
          variant="tinted"
          shape="pill"
          @click="emit('select', 'revoke', entry.id)"
          >{{ labels.revoke }}</Button
        >
      </div>
    </Card>
    <Card v-for="entry in state.exceptions" :key="entry.id" accent="peach" class="space-y-2 rounded-2xl">
      <h3 class="font-display font-semibold tracking-tight">{{ entry.title }} · Ausnahme</h3>
      <p class="tabular-nums">
        {{ money(entry.amount, entry.currency) }} · Fällig {{ invoiceDate(entry.due_on) }} · Vertrag
        {{ entry.contract_version }}
      </p>
      <Button v-if="canSubmit" shape="pill" @click="emit('select', 'exception', entry.id)">{{
        labels.exception
      }}</Button>
    </Card>
    <Card
      v-for="entry in state.adjustments.entries"
      :key="entry.id"
      accent="yellow"
      class="space-y-2 rounded-2xl"
    >
      <div class="flex flex-wrap items-center gap-2">
        <h3 class="font-display font-semibold tracking-tight">{{ entry.title }} · Korrektur</h3>
        <Badge :variant="statusVariant(entry.state)">{{ statuses[entry.state] }}</Badge>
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
        <Button
          v-else-if="state.canCorrect"
          variant="tinted"
          shape="pill"
          size="sm"
          @click="emit('select', 'void', payment.id)"
          >{{ labels.void }}</Button
        >
      </div>
      <div class="flex flex-wrap gap-2">
        <template v-if="!state.staff && entry.state === 'proposed'"
          ><Button shape="pill" @click="emit('select', 'acknowledge', entry.id)">{{
            labels.acknowledge
          }}</Button
          ><Button variant="tinted" shape="pill" @click="emit('select', 'dispute', entry.id)">{{
            labels.dispute
          }}</Button></template
        >
        <Button
          v-if="state.canCorrect && entry.state === 'acknowledged'"
          shape="pill"
          @click="emit('select', 'repayment', entry.id)"
          >{{ labels.repayment }}</Button
        >
        <Button
          v-if="state.canCorrect && entry.state !== 'withdrawn' && !entry.repaid"
          variant="tinted"
          shape="pill"
          @click="emit('select', 'withdraw', entry.id)"
          >{{ labels.withdraw }}</Button
        >
      </div>
    </Card>
  </div>
</template>
