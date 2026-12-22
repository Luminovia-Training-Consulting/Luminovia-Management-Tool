<script setup lang="ts">
import { FilePlus2 } from 'lucide-vue-next'
import { RouterLink } from 'vue-router'
import { ref } from 'vue'
import { money, type FinanceError } from '~/lib/finance'
import { earningStatus, financeTime, type Earning } from '~/lib/finance-details'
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
</script>
<template>
  <Card class="space-y-3">
    <div class="flex flex-wrap items-center justify-between gap-2">
      <h2 class="font-semibold">{{ linked ? 'Auftragshonorar' : 'Honorare' }}</h2>
      <Button v-if="linked" variant="link" @click="$emit('clear')">Alle Honorare</Button>
    </div>
    <AsyncState v-if="loading" state="loading" />
    <AsyncState v-else-if="failure" :state="failure" @retry="$emit('retry')" />
    <p v-else-if="!rows.length" class="text-sm text-muted-foreground">Keine Honorare für diese Auswahl.</p>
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
          <Button variant="outline" @click="$emit('reconcile', row)">{{
            staff ? 'Auftragsabrechnung' : 'Auftragsbestätigung als PDF'
          }}</Button>
          <Button v-if="staff" variant="outline" @click="$emit('series', row.claim_id)"
            >Teil- und Schlussrechnungen</Button
          >
          <Badge variant="secondary">{{ earningStatus[row.stage] }}</Badge>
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
        <p v-if="row.invoice_review_required">
          Abrechnungsprüfung
          {{
            row.invoice_review_status === 'resolved'
              ? 'abgeschlossen'
              : row.invoice_review_status === 'pending'
                ? 'läuft'
                : 'erforderlich'
          }}
        </p>
        <p v-else-if="row.invoice_eligible_at && (row.stage === 'expected' || row.stage === 'completed')">
          Abrechenbar ab {{ financeTime(row.invoice_eligible_at) }}
        </p>
        <p v-if="row.invoice_review_note" class="text-muted-foreground">{{ row.invoice_review_note }}</p>
      </li>
    </ul>
    <Button v-if="rows.length > limit" variant="outline" @click="limit += 25">Weitere Honorare</Button>
  </Card>
</template>
