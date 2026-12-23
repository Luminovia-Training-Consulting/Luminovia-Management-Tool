<script setup lang="ts">
import InfiniteSentinel from '~/components/atoms/InfiniteSentinel.vue'
import Button from '~/components/ui/Button.vue'
import { invoiceDate, money, type FinanceMode } from '~/lib/finance'
import { expenseActions, expenseNames, type Expense, type expenses } from '~/lib/finance-expenses'

defineProps<{
  mode: FinanceMode
  actor: string
  totals: Awaited<ReturnType<typeof expenses>>['totals']
  items: Expense[]
  limit: number
  busy: boolean
}>()

const emit = defineEmits<{
  download: [row: Expense]
  edit: [row: Expense]
  more: []
}>()
</script>

<template>
  <p v-for="total in totals" :key="total.currency" class="text-sm">
    Beantragt {{ money(total.submitted, total.currency) }} · Freigegeben
    {{ money(total.approved, total.currency) }} · Erstattet {{ money(total.paid, total.currency) }} · Offen
    {{ money(total.outstanding, total.currency) }}
  </p>
  <p v-if="!items.length">Keine Auslagen im gewählten Zeitraum.</p>
  <article
    v-for="row in items.slice(0, limit)"
    :key="row.id"
    class="space-y-2 border-t pt-3 text-sm wrap-anywhere"
  >
    <h3 class="font-semibold">{{ row.title }} · {{ expenseNames[row.state] }}</h3>
    <p>
      {{ invoiceDate(row.spent_on) }} · {{ expenseNames[row.category] }} ·
      {{ money(row.requested_amount, row.currency) }} {{ row.lecturer_name }} {{ row.customer_name }}
    </p>
    <p>{{ row.description }}</p>
    <p v-if="row.review_note">{{ row.review_note }}</p>
    <p v-if="row.approved_amount">
      Freigegeben {{ money(row.approved_amount, row.currency) }} {{ row.invoice_number }}
      {{ row.paid_on ? invoiceDate(row.paid_on) : '' }} {{ row.payment_reference }}
    </p>
    <div class="flex flex-wrap gap-2">
      <Button variant="outline" :disabled="busy" @click="emit('download', row)">Beleg laden</Button>
      <Button v-if="expenseActions(mode, actor, row).length" :disabled="busy" @click="emit('edit', row)">{{
        mode === 'personal' ? 'Korrigieren' : 'Auslage bearbeiten'
      }}</Button>
    </div>
  </article>
  <InfiniteSentinel v-if="limit < items.length && !busy" @visible="emit('more')" />
</template>
