<script setup lang="ts">
import { computed, defineAsyncComponent } from 'vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import { invoiceDate, money, type financeCurrencies } from '~/lib/finance'
import { formatDateDe } from '~/lib/format-cache'
import type { Decision, ExceptionOptions } from '~/lib/finance-review'
import { fromSelectValue, selectItem, toSelectValue } from '~/lib/select-items'
import type { WorksheetSummary } from '~/lib/finance-worksheet'
const FinanceWorksheet = defineAsyncComponent(() => import('~/components/organisms/FinanceWorksheet.vue'))

const decision = defineModel<Decision>('decision', { required: true })
const attachment = defineModel<WorksheetSummary | undefined>('attachment')

const props = defineProps<{
  actionLabel: string
  terms?: ExceptionOptions
  termsState: 'loading' | 'unavailable' | 'denied' | 'empty'
  worksheetCurrency?: (typeof financeCurrencies)[number]
  noteLength: number
  busy: boolean
  allowed: boolean
  error: string
}>()

const emit = defineEmits<{
  retryTerms: []
  submit: []
}>()

const contractItems = computed(() => [
  selectItem('Bitte wählen', ''),
  ...(props.terms?.contracts ?? []).map((row) =>
    selectItem(
      `${row.kind === 'master' ? 'Rahmenvertrag' : 'Nachtrag'} v${row.version} · ${formatDateDe(row.effective_from)}`,
      row.id,
    ),
  ),
])
</script>

<template>
  <div class="space-y-4">
    <p v-if="decision.action === 'request'">
      Finanzen prüft diesen Auftrag. Die Anfrage erstellt keine Rechnung.
    </p>
    <template v-else>
      <template v-if="decision.action === 'approve' || decision.action === 'revoke'">
        <AsyncState v-if="!terms" :state="termsState" @retry="emit('retryTerms')" />
        <p v-else-if="terms.active">
          Vertrag v{{ terms.active.contract_version }} · {{ money(terms.active.amount, terms.currency) }} ·
          fällig am {{ invoiceDate(terms.active.due_on) }}
        </p>
        <template v-else-if="decision.action === 'approve' && terms.can_approve && terms.contracts.length">
          <label class="block">
            Vertrag
            <USelect
              :model-value="toSelectValue(decision.contract)"
              :items="contractItems"
              value-key="value"
              label-key="label"
              required
              :disabled="busy"
              @update:model-value="decision.contract = fromSelectValue($event)"
            />
          </label>
          <label class="block">
            Betrag bis {{ money(terms.maximum_amount, terms.currency) }}
            <UInput v-model="decision.amount" inputmode="decimal" :disabled="busy" required />
          </label>
          <label class="block">
            Fällig am
            <UInput v-model="decision.due" type="date" :disabled="busy" required />
          </label>
        </template>
        <p v-else>Keine passende Freigabe verfügbar.</p>
      </template>
      <template v-if="worksheetCurrency">
        <FinanceWorksheet v-model="attachment" :currency="worksheetCurrency" :disabled="busy" />
        <p v-if="attachment" class="whitespace-pre-line">
          Anhang für die Lehrkraft<br />{{ attachment.text }}
        </p>
        <UButton
          v-if="attachment && attachment.cents > 0 && decision.action === 'approve'"
          color="neutral"
          variant="outline"
          :disabled="busy"
          @click="decision.amount = (attachment.cents / 100).toFixed(2)"
          >Offenen Betrag übernehmen</UButton
        >
        <p v-if="noteLength > 1000" role="alert">
          Der Vermerk inklusive Anhang darf maximal 1.000 Zeichen enthalten.
        </p>
      </template>
      <p v-if="decision.action === 'resolve'">
        Die Lehrkraft kann diesen Vermerk lesen. Die Dokumentation gibt keine Rechnung frei.
      </p>
      <label class="block">
        Begründung (mindestens 10 Zeichen)
        <UTextarea v-model="decision.note" required minlength="10" maxlength="1000" :disabled="busy" />
      </label>
    </template>
    <p v-if="error" role="alert">{{ error }}</p>
    <UButton :disabled="!allowed" @click="emit('submit')">{{ actionLabel }}</UButton>
  </div>
</template>
