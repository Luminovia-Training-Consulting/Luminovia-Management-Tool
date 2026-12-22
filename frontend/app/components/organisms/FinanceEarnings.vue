<script setup lang="ts">
import { FilePlus2 } from 'lucide-vue-next'
import { RouterLink } from 'vue-router'
import { ref } from 'vue'
import { money, type FinanceError } from '~/lib/finance'
import { earningStatus, financeTime, type Earning } from '~/lib/finance-details'
import ExportButton from '~/components/atoms/ExportButton.vue'
import Card from '~/components/ui/Card.vue'
import Button from '~/components/ui/Button.vue'
import Badge from '~/components/ui/Badge.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
defineProps<{ rows: Earning[]; staff: boolean; linked: boolean; failure?: FinanceError; loading: boolean }>()
defineEmits<{ reconcile: [row: Earning]; retry: []; clear: []; series: [claim: string] }>()
const limit = ref(25)
function canSubmitInvoice(row: Earning) {
  return (
    !row.invoice_id &&
    row.total_amount > 0 &&
    !row.invoice_review_required &&
    row.invoice_eligible_at !== null &&
    Date.parse(row.invoice_eligible_at) <= Date.now()
  )
}
function stageVariant(stage: Earning['stage']) {
  if (stage === 'paid') return 'success'
  if (stage === 'invoiced') return 'info'
  if (stage === 'review') return 'warning'
  if (stage === 'completed') return 'default'
  return 'secondary'
}
function reviewVariant(status: Earning['invoice_review_status']) {
  if (status === 'resolved') return 'success'
  if (status === 'pending') return 'warning'
  return 'destructive'
}
</script>
<template>
  <Card accent="blue" class="space-y-3 rounded-2xl">
    <div class="flex flex-wrap items-center justify-between gap-2">
      <h2 class="font-semibold">{{ linked ? 'Auftragshonorar' : 'Honorare' }}</h2>
      <Button v-if="linked" variant="link" size="sm" @click="$emit('clear')">Alle Honorare</Button>
    </div>
    <AsyncState v-if="loading" state="loading" />
    <AsyncState v-else-if="failure" :state="failure" @retry="$emit('retry')" />
    <AsyncState v-else-if="!rows.length" state="empty" message="Keine Honorare für diese Auswahl." />
    <ul v-else class="divide-y">
      <li
        v-for="row in rows.slice(0, limit)"
        :key="row.claim_id"
        class="space-y-2 py-3 text-sm wrap-anywhere"
      >
        <div class="flex flex-wrap items-baseline justify-between gap-2">
          <strong v-if="staff">{{ row.title }} · {{ row.lecturer_name }}</strong>
          <RouterLink
            v-else
            :to="{ path: '/orders', query: { job: row.job_id } }"
            class="font-medium text-primary underline"
            >{{ row.title }}</RouterLink
          >
          <span class="font-semibold tabular-nums">{{ money(row.total_amount, row.currency) }}</span>
        </div>
        <div class="flex flex-wrap items-center gap-2">
          <Button v-if="staff" variant="outline" size="sm" @click="$emit('reconcile', row)"
            >Auftragsabrechnung</Button
          >
          <ExportButton v-else format="pdf" size="sm" @click="$emit('reconcile', row)"
            >Auftragsbestätigung als PDF</ExportButton
          >
          <Button v-if="staff" variant="outline" size="sm" @click="$emit('series', row.claim_id)"
            >Teil- und Schlussrechnungen</Button
          >
          <Badge :variant="stageVariant(row.stage)">{{ earningStatus[row.stage] }}</Badge>
          <RouterLink
            v-if="row.invoice_id"
            class="text-primary underline"
            :to="{
              path: '/finance',
              query: staff
                ? { mode: 'staff', reviewInvoice: row.invoice_id }
                : { mode: 'personal', invoice: row.invoice_id },
            }"
            >Rechnung anzeigen</RouterLink
          >
          <Button v-else-if="!staff && canSubmitInvoice(row)" as-child size="sm">
            <RouterLink :to="{ path: '/finance', query: { invoice: 'new', claim: row.claim_id } }">
              <FilePlus2 aria-hidden="true" />Rechnung einreichen
            </RouterLink>
          </Button>
        </div>
        <div v-if="row.invoice_review_required" class="flex flex-wrap items-center gap-2">
          <span class="text-muted-foreground">Abrechnungsprüfung</span>
          <Badge :variant="reviewVariant(row.invoice_review_status)">
            {{
              row.invoice_review_status === 'resolved'
                ? 'abgeschlossen'
                : row.invoice_review_status === 'pending'
                  ? 'läuft'
                  : 'erforderlich'
            }}
          </Badge>
        </div>
        <p v-else-if="row.invoice_eligible_at && (row.stage === 'expected' || row.stage === 'completed')">
          Abrechenbar ab {{ financeTime(row.invoice_eligible_at) }}
        </p>
        <p v-if="row.invoice_review_note" class="text-muted-foreground">{{ row.invoice_review_note }}</p>
      </li>
    </ul>
    <Button v-if="rows.length > limit" variant="outline" size="sm" @click="limit += 25"
      >Weitere Honorare</Button
    >
  </Card>
</template>
