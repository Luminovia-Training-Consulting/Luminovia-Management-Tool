<script setup lang="ts">
import { computed } from 'vue'
import { money, type financeCurrencies } from '~/lib/finance'
import type { JournalInput } from '~/lib/finance-settlement'
import { fromSelectValue, selectItem, toSelectValue } from '~/lib/select-items'

const input = defineModel<JournalInput>('input', { required: true })
const confirmed = defineModel<boolean>('confirmed', { required: true })

const props = defineProps<{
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

const actionKeys = ['payment', 'reversePayment', 'apply', 'unapply', 'refund', 'reverseRefund'] as const
const actionItems = actionKeys.map((value) => ({ value, label: labels[value] }))

const targetItems = computed(() => [
  selectItem(props.choices.length ? 'Bitte auswählen' : 'Keine passenden Einträge', ''),
  ...props.choices.map((item) =>
    selectItem(`${item.reference} · ${money(item.amount, props.currency)}`, item.id),
  ),
])
</script>

<template>
  <div class="space-y-3 border-t border-hairline/80 pt-3">
    <label class="grid gap-1 font-medium">
      Buchung
      <USelect
        v-model="input.action"
        :items="actionItems"
        value-key="value"
        label-key="label"
        :disabled="busy"
      />
    </label>
    <template v-if="cash">
      <label class="grid gap-1 font-medium">
        Betrag {{ currency }}
        <UInput v-model="input.amount" inputmode="decimal" placeholder="0,00" :disabled="busy" />
      </label>
      <label class="grid gap-1 font-medium">
        Zeitpunkt (UTC)
        <UInput v-model="input.at" type="datetime-local" :disabled="busy" />
      </label>
    </template>
    <label v-else class="grid gap-1 font-medium">
      Eintrag
      <USelect
        :model-value="toSelectValue(input.target)"
        :items="targetItems"
        value-key="value"
        label-key="label"
        :disabled="busy"
        @update:model-value="input.target = fromSelectValue($event)"
      />
    </label>
    <label class="grid gap-1 font-medium">
      {{ cash ? 'Referenz' : 'Begründung (mindestens 5 Zeichen)' }}
      <UInput
        v-model="input.reference"
        :maxlength="input.action === 'refund' ? 120 : 1000"
        :disabled="busy"
      />
    </label>
    <UButton
      :aria-pressed="confirmed"
      :color="confirmed ? 'primary' : 'neutral'"
      :variant="confirmed ? 'soft' : 'outline'"
      class="rounded-full"
      :disabled="!canSubmit || busy"
      @click="confirmed = !confirmed"
      >{{ confirmed ? '✓ ' : '' }}Buchung geprüft</UButton
    >
    <UButton
      block
      class="rounded-full"
      :disabled="!canSubmit || !confirmed || busy"
      @click="emit('submit')"
      >{{ labels[input.action] }}</UButton
    >
    <UAlert v-if="errorText" color="error" variant="subtle" role="alert" :description="errorText" />
  </div>
</template>
