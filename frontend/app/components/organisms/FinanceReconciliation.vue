<script setup lang="ts">
import type { z } from 'zod'
import { money, type FinanceError } from '~/lib/finance'
import { reconciliationAmounts } from '~/lib/finance-assignment'
import type { assignmentFinanceSchema } from '../../../shared/finance/assignment-finance-schema'
import AsyncState from '~/components/molecules/AsyncState.vue'
import Badge from '~/components/ui/Badge.vue'

type AssignmentFinance = z.infer<typeof assignmentFinanceSchema>

const props = withDefaults(
  defineProps<{
    report?: AssignmentFinance
    loading: boolean
    failure?: FinanceError
  }>(),
  { report: undefined, failure: undefined },
)
defineEmits<{ retry: [] }>()

const invoiceStates: Record<string, string> = {
  submitted: 'Eingereicht',
  approved: 'Genehmigt',
  paid: 'Bezahlt',
  rejected: 'Abgelehnt',
  cancelled: 'Storniert',
}

function amount(value: string, currency?: AssignmentFinance['currency']) {
  return props.report ? money(value, currency ?? props.report.currency) : value
}

function stateLabel(state: string) {
  return invoiceStates[state] ?? state
}
</script>
<template>
  <AsyncState v-if="loading" state="loading" />
  <AsyncState v-else-if="failure" :state="failure" @retry="$emit('retry')" />
  <div v-else-if="report" class="space-y-5 text-sm">
    <div class="flex flex-wrap items-center justify-between gap-2">
      <Badge variant="secondary">{{ report.claim_status }}</Badge>
      <span class="text-xs text-muted-foreground">{{ report.currency }}</span>
    </div>
    <dl class="space-y-2 border-b pb-4">
      <div class="flex flex-wrap justify-between gap-2">
        <dt class="text-muted-foreground">{{ reconciliationAmounts.agreed_lecturer }}</dt>
        <dd class="font-medium tabular-nums">{{ amount(report.agreed_lecturer) }}</dd>
      </div>
      <div class="flex flex-wrap justify-between gap-2">
        <dt class="text-muted-foreground">{{ reconciliationAmounts.adjustment_lecturer }}</dt>
        <dd class="tabular-nums">{{ amount(report.adjustment_lecturer) }}</dd>
      </div>
      <div v-if="report.agreed_customer !== null" class="flex flex-wrap justify-between gap-2">
        <dt class="text-muted-foreground">{{ reconciliationAmounts.agreed_customer }}</dt>
        <dd class="font-medium tabular-nums">{{ amount(report.agreed_customer) }}</dd>
      </div>
      <div v-if="report.contract_margin !== null" class="flex flex-wrap justify-between gap-2">
        <dt class="text-muted-foreground">{{ reconciliationAmounts.contract_margin }}</dt>
        <dd class="font-medium tabular-nums">{{ amount(report.contract_margin) }}</dd>
      </div>
      <div v-if="report.cancellation_compensation !== null" class="flex flex-wrap justify-between gap-2">
        <dt class="text-muted-foreground">{{ reconciliationAmounts.cancellation_compensation }}</dt>
        <dd class="tabular-nums">{{ amount(report.cancellation_compensation) }}</dd>
      </div>
      <div v-if="report.delivered_minutes !== null" class="flex flex-wrap justify-between gap-2">
        <dt class="text-muted-foreground">Bestätigte Durchführung</dt>
        <dd class="tabular-nums">{{ report.delivered_minutes }} min</dd>
      </div>
      <div v-if="report.recorded_teaching_minutes !== null" class="flex flex-wrap justify-between gap-2">
        <dt class="text-muted-foreground">Eingereichte Zeiterfassung</dt>
        <dd class="tabular-nums">{{ report.recorded_teaching_minutes }} min</dd>
      </div>
      <div v-if="report.approved_timesheet_minutes !== null" class="flex flex-wrap justify-between gap-2">
        <dt class="text-muted-foreground">Geprüfte Unterrichtszeit</dt>
        <dd class="tabular-nums">{{ report.approved_timesheet_minutes }} min</dd>
      </div>
    </dl>
    <section v-if="report.lecturer_invoices.length" class="space-y-2 border-b pb-4">
      <h3 class="font-semibold">Dozierendenrechnungen</h3>
      <ul class="space-y-1">
        <li
          v-for="invoice in report.lecturer_invoices"
          :key="invoice.id"
          class="flex flex-wrap justify-between gap-2 wrap-anywhere"
        >
          <span>{{ invoice.number }} · {{ stateLabel(invoice.state) }}</span>
          <span class="tabular-nums">{{ amount(invoice.amount) }}</span>
        </li>
      </ul>
      <dl class="space-y-1 pt-2">
        <div v-if="report.lecturer_invoiced !== null" class="flex flex-wrap justify-between gap-2">
          <dt class="text-muted-foreground">{{ reconciliationAmounts.lecturer_invoiced }}</dt>
          <dd class="tabular-nums">{{ amount(report.lecturer_invoiced) }}</dd>
        </div>
        <div v-if="report.lecturer_paid !== null" class="flex flex-wrap justify-between gap-2">
          <dt class="text-muted-foreground">{{ reconciliationAmounts.lecturer_paid }}</dt>
          <dd class="tabular-nums">{{ amount(report.lecturer_paid) }}</dd>
        </div>
        <div v-if="report.lecturer_outstanding !== null" class="flex flex-wrap justify-between gap-2">
          <dt class="text-muted-foreground">{{ reconciliationAmounts.lecturer_outstanding }}</dt>
          <dd class="font-medium tabular-nums">{{ amount(report.lecturer_outstanding) }}</dd>
        </div>
      </dl>
    </section>
    <section v-if="report.customer_invoice_number" class="space-y-2 border-b pb-4">
      <h3 class="font-semibold wrap-anywhere">Kundenrechnung · {{ report.customer_invoice_number }}</h3>
      <p v-if="report.customer_invoice_grouped" role="status" class="rounded-md border bg-muted p-3 text-xs">
        Diese Rechnung umfasst mehrere Aufträge. Zahlungen werden auf Rechnungsebene abgeglichen.
      </p>
      <dl class="space-y-1 pt-1">
        <div v-if="report.customer_invoiced !== null" class="flex flex-wrap justify-between gap-2">
          <dt class="text-muted-foreground">{{ reconciliationAmounts.customer_invoiced }}</dt>
          <dd class="tabular-nums">{{ amount(report.customer_invoiced) }}</dd>
        </div>
        <div v-if="report.customer_net_invoiced !== null" class="flex flex-wrap justify-between gap-2">
          <dt class="text-muted-foreground">{{ reconciliationAmounts.customer_net_invoiced }}</dt>
          <dd class="tabular-nums">{{ amount(report.customer_net_invoiced) }}</dd>
        </div>
        <div v-if="report.customer_received !== null" class="flex flex-wrap justify-between gap-2">
          <dt class="text-muted-foreground">{{ reconciliationAmounts.customer_received }}</dt>
          <dd class="tabular-nums">{{ amount(report.customer_received) }}</dd>
        </div>
        <div v-if="report.customer_retained !== null" class="flex flex-wrap justify-between gap-2">
          <dt class="text-muted-foreground">{{ reconciliationAmounts.customer_retained }}</dt>
          <dd class="tabular-nums">{{ amount(report.customer_retained) }}</dd>
        </div>
        <div v-if="report.customer_outstanding !== null" class="flex flex-wrap justify-between gap-2">
          <dt class="text-muted-foreground">{{ reconciliationAmounts.customer_outstanding }}</dt>
          <dd class="font-medium tabular-nums">{{ amount(report.customer_outstanding) }}</dd>
        </div>
      </dl>
    </section>
    <section v-if="report.expenses.length" class="space-y-2">
      <h3 class="font-semibold">Auslagen in Originalwährung</h3>
      <ul class="space-y-1">
        <li v-for="expense in report.expenses" :key="expense.currency" class="tabular-nums wrap-anywhere">
          {{ expense.currency }} · Genehmigt {{ amount(expense.approved, expense.currency) }} · Gezahlt
          {{ amount(expense.paid, expense.currency) }} · Offen
          {{ amount(expense.outstanding, expense.currency) }}
        </li>
      </ul>
    </section>
  </div>
</template>
