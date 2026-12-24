<script setup lang="ts">
import { financeStatuses, money } from '~/lib/finance'
import { companyResolved, reviewReasons, type Decision, type ReviewQueue } from '~/lib/finance-review'

defineProps<{ queue: ReviewQueue }>()

const emit = defineEmits<{
  start: [action: Decision['action'], id: string, name: string]
}>()

function invoiceStatusLabel(status: string): string {
  if (status in financeStatuses) return financeStatuses[status as keyof typeof financeStatuses]
  if (status === 'registered') return 'Erfasst'
  if (status === 'partially_paid') return 'Teilbezahlt'
  return status
}
</script>

<template>
  <p v-if="!queue.rows.length" class="text-muted-foreground">Keine passenden Vorgänge vorhanden.</p>
  <template v-else-if="queue.tab === 'personal'">
    <article v-for="row in queue.rows" :key="row.claim_id" class="space-y-2 border-t pt-3">
      <h3 class="font-medium">{{ row.title }}</h3>
      <p>{{ reviewReasons[row.reason] }}</p>
      <p v-if="row.review_status">
        {{ row.review_status === 'pending' ? 'Prüfung angefragt' : 'Prüfung abgeschlossen' }}
      </p>
      <UButton v-else @click="emit('start', 'request', row.claim_id, row.title)">Prüfung anfragen</UButton>
      <p v-if="row.resolution_note" class="whitespace-pre-wrap break-words">{{ row.resolution_note }}</p>
    </article>
  </template>
  <template v-else-if="queue.tab === 'staff'">
    <article v-for="row in queue.rows" :key="row.id" class="space-y-2 border-t pt-3">
      <h3 class="font-medium">{{ row.title }} · {{ row.lecturer_name }}</h3>
      <p>
        {{ reviewReasons[row.reason] }} · Angefragt am
        {{ new Date(row.requested_at).toLocaleDateString('de-DE') }}
      </p>
      <p>Vereinbartes Honorar {{ money(row.accepted_total, row.currency) }}</p>
      <div class="flex flex-wrap gap-2">
        <UButton @click="emit('start', 'resolve', row.id, row.title)">Prüfung dokumentieren</UButton>
        <UButton
          v-if="row.reason !== 'schedule_mismatch'"
          color="neutral"
          variant="outline"
          @click="emit('start', 'approve', row.id, row.title)"
          >Ausnahme prüfen</UButton
        >
      </div>
    </article>
  </template>
  <template v-else-if="queue.tab === 'company'">
    <article v-for="row in queue.rows" :key="row.claim_id" class="space-y-2 border-t pt-3">
      <h3 class="font-medium">{{ row.job_title }} · {{ row.lecturer_name }}</h3>
      <p v-for="invoice in row.invoices" :key="invoice.number">
        {{ invoice.number }} · {{ invoiceStatusLabel(invoice.status) }}
      </p>
      <p v-if="!companyResolved(row)">Zuerst alle betroffenen Rechnungen stornieren oder ablehnen.</p>
      <UButton
        :disabled="!companyResolved(row)"
        @click="emit('start', 'company', row.claim_id, row.job_title)"
        >Reklamation abschließen</UButton
      >
    </article>
  </template>
  <template v-else>
    <article v-for="row in queue.rows" :key="row.request_id" class="space-y-2 border-t pt-3">
      <h3 class="font-medium">{{ row.title }} · {{ row.lecturer_name }}</h3>
      <UButton color="neutral" variant="outline" @click="emit('start', 'revoke', row.request_id, row.title)"
        >Freigabe prüfen</UButton
      >
    </article>
  </template>
</template>
