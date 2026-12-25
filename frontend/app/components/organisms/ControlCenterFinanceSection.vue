<script setup lang="ts">
import ExportButton from '~/components/atoms/ExportButton.vue'
import PortalDisclosure from '~/components/atoms/PortalDisclosure.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import { formatControlMonth } from '~/composables/admin/useControlCenter'
import type { confirmedFinance } from '~/lib/control'
import { money } from '~/lib/finance'

const open = defineModel<boolean>('open', { required: true })

defineProps<{
  finance: Awaited<ReturnType<typeof confirmedFinance>> | undefined
  financeError: boolean
  financeExportError: string
  exporting: boolean
}>()

const emit = defineEmits<{
  download: []
  retry: []
}>()
</script>

<template>
  <PortalDisclosure
    v-model:open="open"
    class="rounded-2xl"
    trigger-class="rounded-2xl px-5 py-4"
    content-class="grid gap-3 p-5 text-sm"
  >
    <template #summary>
      <div class="flex flex-wrap items-center gap-2">
        <h2 class="font-display text-lg font-semibold tracking-tight">Bestätigte Aufträge &amp; Zahlungen</h2>
        <UBadge
          :color="financeError ? 'error' : finance ? 'success' : 'neutral'"
          :variant="financeError || finance ? 'subtle' : 'outline'"
          class="tabular-nums"
        >
          {{
            financeError
              ? 'Fehler'
              : finance
                ? `${finance.months.length} Monate`
                : open
                  ? 'Lädt …'
                  : 'Minimiert'
          }}
        </UBadge>
      </div>
    </template>
    <template v-if="open">
      <UAlert
        v-if="financeExportError"
        color="error"
        variant="subtle"
        role="alert"
        :description="financeExportError"
      />
      <div v-if="finance?.months.length" class="flex justify-end">
        <ExportButton format="csv" :disabled="exporting" :loading="exporting" @click="emit('download')"
          >CSV exportieren</ExportButton
        >
      </div>
      <AsyncState v-if="financeError" state="unavailable" @retry="emit('retry')" />
      <AsyncState v-else-if="!finance" state="loading" />
      <p v-else-if="!finance.months.length" class="text-muted">Keine Buchungen.</p>
      <template v-else
        ><div
          v-for="month in finance.months"
          :key="month.month + month.currency"
          class="grid gap-2 border-t border-hairline/80 pt-2 tabular-nums md:grid-cols-2 xl:grid-cols-5"
        >
          <strong>{{ formatControlMonth(month.month) }} · {{ month.currency }}</strong>
          <span>Honorare {{ money(month.accepted_lecturer_cost, month.currency) }}</span>
          <span>Zahlungen {{ money(month.lecturer_invoice_payments, month.currency) }}</span>
          <template v-if="finance.gross_authorized"
            ><span
              >Umsatz
              {{
                month.accepted_gross_known !== null
                  ? money(month.accepted_gross_known, month.currency)
                  : 'unbekannt'
              }}
              {{ month.unknown_gross_claims ? '(' + month.unknown_gross_claims + ' offen)' : '' }}</span
            ><span
              >Marge
              {{
                month.accepted_margin_known !== null
                  ? money(month.accepted_margin_known, month.currency)
                  : 'unbekannt'
              }}</span
            ></template
          >
        </div></template
      >
    </template>
  </PortalDisclosure>
</template>
