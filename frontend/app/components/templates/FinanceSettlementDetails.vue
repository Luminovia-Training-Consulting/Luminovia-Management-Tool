<script setup lang="ts">
import { useScopedAction } from "~/composables/useScopedAction";
import {
  reconciliation,
  reconciliationAmounts,
} from "~/lib/finance-assignment";
import {
  earningStatus,
  financeTime,
  type Earning,
} from "~/lib/finance-details";
import { money, type FinanceMode } from "~/lib/finance";
import PanelDrawer from "~/components/molecules/PanelDrawer.vue";
import AsyncState from "~/components/molecules/AsyncState.vue";

const props = defineProps<{ item: Earning; mode: FinanceMode }>();
const emit = defineEmits<{ close: [] }>();
const minutes = {
  delivered_minutes: "Bestätigte Leistung",
  recorded_teaching_minutes: "Erfasster Unterricht",
  approved_timesheet_minutes: "Freigegebene Arbeitszeit",
} as const;
const { data, state, retry } = useScopedAction(
  () => (props.mode === "staff" ? props.item.claim_id : undefined),
  async (rpc) => {
    const result = await reconciliation(rpc, props.item.claim_id);
    if (result.currency !== props.item.currency)
      throw new Error("currency_mismatch");
    return result;
  },
);
</script>

<template>
  <PanelDrawer
    open
    :title="mode === 'staff' ? 'Auftragsabrechnung' : 'Auftragshonorar'"
    :description="item.title"
    @update:open="!$event && emit('close')"
  >
    <section v-if="mode === 'personal'" class="space-y-3 text-sm">
      <h3 class="font-medium">{{ item.title }}</h3>
      <p>{{ money(item.total_amount, item.currency) }}</p>
      <p>{{ earningStatus[item.stage] }}</p>
      <p v-if="item.invoice_eligible_at">
        Abrechenbar ab {{ financeTime(item.invoice_eligible_at) }}
      </p>
      <p v-if="item.invoice_review_note" class="text-muted-foreground">
        {{ item.invoice_review_note }}
      </p>
    </section>
    <AsyncState v-else-if="!data" :state="state" @retry="retry++" />
    <section v-else class="space-y-4 text-sm">
      <h3 class="font-medium">{{ item.lecturer_name }}</h3>
      <dl class="space-y-1">
        <template v-for="(label, key) in reconciliationAmounts" :key="key">
          <div
            v-if="data[key] !== null"
            class="flex flex-wrap justify-between gap-2"
          >
            <dt>{{ label }}</dt>
            <dd class="font-medium tabular-nums">
              {{ money(data[key]!, data.currency) }}
            </dd>
          </div>
        </template>
        <template v-for="(label, key) in minutes" :key="key">
          <div
            v-if="data[key] !== null"
            class="flex flex-wrap justify-between gap-2"
          >
            <dt>{{ label }}</dt>
            <dd>{{ data[key] }} min</dd>
          </div>
        </template>
      </dl>
      <p v-if="data.customer_invoice_number">
        Kundenrechnung {{ data.customer_invoice_number }}
        {{ data.customer_invoice_grouped ? "· Sammelrechnung" : "" }}
      </p>
      <section v-if="data.lecturer_invoices.length">
        <h3 class="font-medium">Honorarrechnungen</h3>
        <p v-for="invoice in data.lecturer_invoices" :key="invoice.id">
          {{ invoice.number }} · {{ invoice.state }} ·
          {{ money(invoice.amount, data.currency) }}
        </p>
      </section>
      <section v-if="data.expenses.length">
        <h3 class="font-medium">Auslagen</h3>
        <p v-for="(row, index) in data.expenses" :key="index">
          Freigegeben {{ money(row.approved, row.currency) }} · Erstattet
          {{ money(row.paid, row.currency) }} · Offen
          {{ money(row.outstanding, row.currency) }}
        </p>
      </section>
    </section>
  </PanelDrawer>
</template>
