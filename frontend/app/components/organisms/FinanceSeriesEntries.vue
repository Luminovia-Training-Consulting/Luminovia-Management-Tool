<script setup lang="ts">
import AsyncState from '~/components/molecules/AsyncState.vue'
import Button from '~/components/ui/Button.vue'
import Card from '~/components/ui/Card.vue'
import { invoiceDate, money } from '~/lib/finance'
import type { SeriesAction, SeriesData } from '~/lib/finance-series'

type SeriesStatus =
  SeriesData['entries'][number]['state'] | SeriesData['adjustments']['entries'][number]['state']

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
</script>
<template>
  <div class="space-y-3 break-words text-sm">
    <Button variant="outline" @click="emit('refresh')">Aktualisieren</Button>
    <template v-if="state.options">
      <h3 class="font-semibold">{{ state.earning?.title }} · {{ state.earning?.lecturer_name }}</h3>
      <p>
        Obergrenze {{ money(state.options.ceiling, state.options.currency) }} · Angerechnet
        {{ money(state.options.credited, state.options.currency) }}
      </p>
      <Button
        v-if="state.options.contracts.length && (state.options.can_interim || state.options.can_final)"
        @click="emit('select', 'approve')"
        >{{ state.options.can_interim ? 'Teilrechnung' : 'Schlussrechnung' }} freigeben</Button
      >
      <Button
        v-if="state.canCorrect && state.adjustments.options?.can_propose"
        variant="outline"
        @click="emit('select', 'propose')"
        >{{ labels.propose }}</Button
      >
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
      <h3 class="font-medium">
        {{ entry.title }} · {{ entry.kind === 'interim' ? 'Teilrechnung' : 'Schlussrechnung' }}
      </h3>
      <p>{{ statuses[entry.state] }} · Vertrag {{ entry.contract_version }} · {{ entry.invoice_number }}</p>
      <p>
        {{ money(entry.gross_amount, entry.currency) }} abzüglich
        {{ money(entry.credit_amount, entry.currency) }} · Fällig {{ invoiceDate(entry.due_on) }}
      </p>
      <strong>{{ money(entry.amount, entry.currency) }}</strong>
      <p>{{ entry.note }}</p>
      <p v-for="credit in entry.credits" :key="credit.payment_id">
        {{ credit.invoice_number }} · {{ money(credit.amount, entry.currency) }}
      </p>
      <Button
        v-if="!state.staff && canSubmit && entry.state === 'ready'"
        @click="emit('select', 'submit', entry.id)"
        >{{ labels.submit }}</Button
      >
      <Button
        v-if="state.staff && (entry.state === 'ready' || entry.state === 'stale')"
        variant="outline"
        @click="emit('select', 'revoke', entry.id)"
        >{{ labels.revoke }}</Button
      >
    </Card>
    <Card v-for="entry in state.exceptions" :key="entry.id" class="space-y-2">
      <h3 class="font-medium">{{ entry.title }} · Ausnahme</h3>
      <p>
        {{ money(entry.amount, entry.currency) }} · Fällig {{ invoiceDate(entry.due_on) }} · Vertrag
        {{ entry.contract_version }}
      </p>
      <Button v-if="canSubmit" @click="emit('select', 'exception', entry.id)">{{ labels.exception }}</Button>
    </Card>
    <Card v-for="entry in state.adjustments.entries" :key="entry.id" class="space-y-2">
      <h3 class="font-medium">{{ entry.title }} · Korrektur</h3>
      <p>
        {{ statuses[entry.state] }} · Fällig {{ invoiceDate(entry.due_on) }} · Vertrag
        {{ entry.contract_version }}
      </p>
      <p>
        Geprüft {{ money(entry.reviewed_total, entry.currency) }} · Angerechnet
        {{ money(entry.credited, entry.currency) }} · Saldo {{ money(entry.balance, entry.currency) }}
      </p>
      <p>
        Zurückgezahlt {{ money(entry.repaid, entry.currency) }} · Offen
        {{ money(entry.outstanding, entry.currency) }}
      </p>
      <p>{{ entry.note }}</p>
      <p v-if="entry.dispute_note">{{ entry.dispute_note }}</p>
      <p v-if="entry.withdrawal_note">{{ entry.withdrawal_note }}</p>
      <p v-for="credit in entry.credits" :key="credit.payment_id">
        {{ credit.invoice_number }} · {{ money(credit.amount, entry.currency) }}
      </p>
      <div v-for="payment in entry.repayments" :key="payment.id">
        <p>
          {{ invoiceDate(payment.received_on) }} · {{ money(payment.amount, entry.currency) }} ·
          {{ payment.reference }}
        </p>
        <p v-if="payment.voided_at">Storniert · {{ payment.void_note }}</p>
        <Button v-else-if="state.canCorrect" variant="outline" @click="emit('select', 'void', payment.id)">{{
          labels.void
        }}</Button>
      </div>
      <template v-if="!state.staff && entry.state === 'proposed'"
        ><Button @click="emit('select', 'acknowledge', entry.id)">{{ labels.acknowledge }}</Button
        ><Button variant="outline" @click="emit('select', 'dispute', entry.id)">{{
          labels.dispute
        }}</Button></template
      >
      <Button
        v-if="state.canCorrect && entry.state === 'acknowledged'"
        @click="emit('select', 'repayment', entry.id)"
        >{{ labels.repayment }}</Button
      >
      <Button
        v-if="state.canCorrect && entry.state !== 'withdrawn' && !entry.repaid"
        variant="outline"
        @click="emit('select', 'withdraw', entry.id)"
        >{{ labels.withdraw }}</Button
      >
    </Card>
  </div>
</template>
