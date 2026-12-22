<script setup lang="ts">
import Alert from '~/components/ui/Alert.vue'
import Button from '~/components/ui/Button.vue'
import Input from '~/components/ui/Input.vue'
import Select from '~/components/ui/Select.vue'
import { money, type financeCurrencies } from '~/lib/finance'
import type { JournalInput } from '~/lib/finance-settlement'

const input = defineModel<JournalInput>('input', { required: true })
const confirmed = defineModel<boolean>('confirmed', { required: true })

defineProps<{
  currency: (typeof financeCurrencies)[number]
  cash: boolean
  choices: { id: string; reference: string; amount: string | number }[]
  canSubmit: boolean
  busy: boolean
  errorText: string
}>()

const emit = defineEmits<{ submit: [] }>()

const labels = {
  payment: 'Zahlung erfassen',
  reversePayment: 'Zahlung stornieren',
  apply: 'Gutschrift anrechnen',
  unapply: 'Anrechnung stornieren',
  refund: 'Erstattung erfassen',
  reverseRefund: 'Erstattung stornieren',
}
</script>

<template>
  <div class="space-y-3 border-t border-hairline/80 pt-3">
    <label class="grid gap-1 font-medium">
      Buchung
      <Select v-model="input.action" :disabled="busy">
        <option v-for="(label, key) in labels" :key="key" :value="key">{{ label }}</option>
      </Select>
    </label>
    <template v-if="cash">
      <label class="grid gap-1 font-medium">
        Betrag {{ currency }}
        <Input v-model="input.amount" inputmode="decimal" placeholder="0,00" :disabled="busy" />
      </label>
      <label class="grid gap-1 font-medium">
        Zeitpunkt (UTC)
        <Input v-model="input.at" type="datetime-local" :disabled="busy" />
      </label>
    </template>
    <label v-else class="grid gap-1 font-medium">
      Eintrag
      <Select v-model="input.target" :disabled="busy">
        <option value="">{{ choices.length ? 'Bitte auswählen' : 'Keine passenden Einträge' }}</option>
        <option v-for="item in choices" :key="item.id" :value="item.id">
          {{ item.reference }} · {{ money(item.amount, currency) }}
        </option>
      </Select>
    </label>
    <label class="grid gap-1 font-medium">
      {{ cash ? 'Referenz' : 'Begründung (mindestens 5 Zeichen)' }}
      <Input v-model="input.reference" :maxlength="input.action === 'refund' ? 120 : 1000" :disabled="busy" />
    </label>
    <Button
      :aria-pressed="confirmed"
      :variant="confirmed ? 'tinted' : 'outline'"
      shape="pill"
      :disabled="!canSubmit || busy"
      @click="confirmed = !confirmed"
      >{{ confirmed ? '✓ ' : '' }}Buchung geprüft</Button
    >
    <Button
      shape="pill"
      class="w-full"
      :disabled="!canSubmit || !confirmed || busy"
      @click="emit('submit')"
      >{{ labels[input.action] }}</Button
    >
    <Alert v-if="errorText" tone="destructive">{{ errorText }}</Alert>
  </div>
</template>
