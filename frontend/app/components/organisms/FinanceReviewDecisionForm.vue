<script setup lang="ts">
import { defineAsyncComponent } from 'vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
const FinanceWorksheet = defineAsyncComponent(() => import('~/components/organisms/FinanceWorksheet.vue'))
import Button from '~/components/ui/Button.vue'
import Input from '~/components/ui/Input.vue'
import Select from '~/components/ui/Select.vue'
import Textarea from '~/components/ui/Textarea.vue'
import { invoiceDate, money, type financeCurrencies } from '~/lib/finance'
import { formatDateDe } from '~/lib/format-cache'
import type { Decision, ExceptionOptions } from '~/lib/finance-review'
import type { WorksheetSummary } from '~/lib/finance-worksheet'

const decision = defineModel<Decision>('decision', { required: true })
const attachment = defineModel<WorksheetSummary | undefined>('attachment')

defineProps<{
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
            <Select v-model="decision.contract" required :disabled="busy">
              <option value="">Bitte wählen</option>
              <option v-for="row in terms.contracts" :key="row.id" :value="row.id">
                {{ row.kind === 'master' ? 'Rahmenvertrag' : 'Nachtrag' }} v{{ row.version }} ·
                {{ formatDateDe(row.effective_from) }}
              </option>
            </Select>
          </label>
          <label class="block">
            Betrag bis {{ money(terms.maximum_amount, terms.currency) }}
            <Input v-model="decision.amount" inputmode="decimal" :disabled="busy" required />
          </label>
          <label class="block">
            Fällig am
            <Input v-model="decision.due" type="date" :disabled="busy" required />
          </label>
        </template>
        <p v-else>Keine passende Freigabe verfügbar.</p>
      </template>
      <template v-if="worksheetCurrency">
        <FinanceWorksheet v-model="attachment" :currency="worksheetCurrency" :disabled="busy" />
        <p v-if="attachment" class="whitespace-pre-line">
          Anhang für die Lehrkraft<br />{{ attachment.text }}
        </p>
        <Button
          v-if="attachment && attachment.cents > 0 && decision.action === 'approve'"
          variant="outline"
          :disabled="busy"
          @click="decision.amount = (attachment.cents / 100).toFixed(2)"
          >Offenen Betrag übernehmen</Button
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
        <Textarea v-model="decision.note" required minlength="10" maxlength="1000" :disabled="busy" />
      </label>
    </template>
    <p v-if="error" role="alert">{{ error }}</p>
    <Button :disabled="!allowed" @click="emit('submit')">{{ actionLabel }}</Button>
  </div>
</template>
