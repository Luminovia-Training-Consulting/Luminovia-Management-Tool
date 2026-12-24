<script setup lang="ts">
import { computed } from 'vue'
import PortalFilePicker from '~/components/atoms/PortalFilePicker.vue'
import { invoiceDate, money } from '~/lib/finance'
import type { SeriesAction, SeriesData, SeriesForm } from '~/lib/finance-series'
import { fromSelectValue, selectItem, toSelectValue } from '~/lib/select-items'

type SeriesTarget =
  | SeriesData['entries'][number]
  | SeriesData['exceptions'][number]
  | SeriesData['adjustments']['entries'][number]
type SeriesRules = NonNullable<SeriesData['options']> | NonNullable<SeriesData['adjustments']['options']>
type SeriesTextField = Exclude<keyof SeriesForm, 'action'>

const props = defineProps<{
  form: SeriesForm
  target?: SeriesTarget
  earningTitle?: string
  rules: SeriesRules | null
  isDocument: boolean
  busy: boolean
  file?: File
  errorText: string
  confirmed: boolean
  canSubmitCommand: boolean
  labels: Record<SeriesAction, string>
}>()
const emit = defineEmits<{
  updateField: [key: SeriesTextField, value: string]
  pick: [file: File]
  upload: []
  toggleConfirmed: []
  submit: []
  back: []
}>()

const contractItems = computed(() => [
  selectItem('Bitte auswählen', ''),
  ...(props.rules?.contracts ?? []).map((contract) =>
    selectItem(
      `${contract.kind === 'master' ? 'Hauptvertrag' : 'Nachtrag'} · Version ${contract.version}`,
      contract.id,
    ),
  ),
])
</script>
<template>
  <div class="space-y-3 text-sm wrap-anywhere">
    <h3 class="font-display font-semibold tracking-tight">{{ labels[form.action] }}</h3>
    <p>{{ target?.title ?? earningTitle }}</p>
    <p v-if="target && 'amount' in target" class="tabular-nums">
      {{ money(target.amount, target.currency) }} · Fällig {{ invoiceDate(target.due_on) }}
    </p>
    <p v-if="target && 'balance' in target" class="tabular-nums">
      Korrektur {{ money(target.balance, target.currency) }} · Offen
      {{ money(target.outstanding, target.currency) }}
    </p>
    <template v-if="rules">
      <p class="text-muted-foreground tabular-nums">
        Obergrenze {{ money(rules.ceiling, rules.currency) }} · Angerechnet
        {{ money(rules.credited, rules.currency) }}
      </p>
      <label class="grid gap-1 font-medium"
        >Vertragsversion<USelect
          :model-value="toSelectValue(form.contract)"
          :items="contractItems"
          value-key="value"
          label-key="label"
          :disabled="busy"
          @update:model-value="emit('updateField', 'contract', fromSelectValue($event))"
      /></label>
    </template>
    <template v-if="isDocument">
      <label class="grid gap-1 font-medium"
        >Rechnungsnummer<UInput
          :model-value="form.number"
          maxlength="80"
          :disabled="busy"
          @update:model-value="emit('updateField', 'number', String($event ?? ''))"
      /></label>
      <PortalFilePicker
        label="Rechnungsdatei"
        accept=".pdf"
        :disabled="busy"
        @select="emit('pick', $event)"
      />
      <p v-if="file" class="text-muted-foreground wrap-anywhere">{{ file.name }}</p>
      <UButton
        v-if="!form.document"
        color="primary"
        variant="soft"
        class="rounded-full"
        :disabled="busy || !file"
        @click="emit('upload')"
        >PDF hochladen</UButton
      >
      <UAlert v-else color="success" variant="soft" role="status" title="PDF geprüft und gespeichert" />
    </template>
    <label v-if="rules || form.action === 'repayment'" class="grid gap-1 font-medium"
      >{{ form.action === 'propose' ? 'Geprüfter Gesamtbetrag' : 'Betrag'
      }}<UInput
        inputmode="decimal"
        :model-value="form.amount"
        :disabled="busy"
        placeholder="0,00"
        @update:model-value="emit('updateField', 'amount', String($event ?? ''))"
    /></label>
    <label v-if="rules || isDocument || form.action === 'repayment'" class="grid gap-1 font-medium"
      >{{ isDocument ? 'Ausstellungsdatum' : form.action === 'repayment' ? 'Zahlungseingang' : 'Fälligkeit'
      }}<UInput
        type="date"
        :model-value="form.due"
        :disabled="busy"
        @update:model-value="emit('updateField', 'due', String($event ?? ''))"
    /></label>
    <label v-if="!isDocument && form.action !== 'acknowledge'" class="grid gap-1 font-medium"
      >{{
        form.action === 'repayment'
          ? 'Referenz (mindestens 3 Zeichen)'
          : 'Begründung (mindestens 10 Zeichen)'
      }}<UTextarea
        :model-value="form.note"
        :maxlength="form.action === 'repayment' ? 200 : 1000"
        :disabled="busy"
        @update:model-value="emit('updateField', 'note', String($event ?? ''))"
    /></label>
    <UButton
      :aria-pressed="confirmed"
      :color="confirmed ? 'primary' : 'neutral'"
      :variant="confirmed ? 'soft' : 'outline'"
      class="rounded-full"
      :disabled="busy || !canSubmitCommand"
      @click="emit('toggleConfirmed')"
      >{{ confirmed ? '✓ ' : '' }}Angaben geprüft</UButton
    >
    <UAlert v-if="errorText" color="error" variant="soft" role="alert" :title="errorText" />
    <div class="flex flex-wrap gap-2">
      <UButton
        color="primary"
        variant="solid"
        class="rounded-full"
        :disabled="busy || !confirmed || !canSubmitCommand"
        @click="emit('submit')"
        >{{ labels[form.action] }}</UButton
      ><UButton color="neutral" variant="ghost" class="rounded-full" :disabled="busy" @click="emit('back')"
        >Zurück</UButton
      >
    </div>
  </div>
</template>
