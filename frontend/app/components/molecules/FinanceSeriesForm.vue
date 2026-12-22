<script setup lang="ts">
import Alert from '~/components/ui/Alert.vue'
import Button from '~/components/ui/Button.vue'
import FilePicker from '~/components/ui/FilePicker.vue'
import Input from '~/components/ui/Input.vue'
import Select from '~/components/ui/Select.vue'
import Textarea from '~/components/ui/Textarea.vue'
import { invoiceDate, money } from '~/lib/finance'
import type { SeriesAction, SeriesData, SeriesForm } from '~/lib/finance-series'

type SeriesTarget =
  | SeriesData['entries'][number]
  | SeriesData['exceptions'][number]
  | SeriesData['adjustments']['entries'][number]
type SeriesRules = NonNullable<SeriesData['options']> | NonNullable<SeriesData['adjustments']['options']>
type SeriesTextField = Exclude<keyof SeriesForm, 'action'>

defineProps<{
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
        >Vertragsversion<Select
          :model-value="form.contract"
          :disabled="busy"
          @update:model-value="emit('updateField', 'contract', $event ?? '')"
          ><option value="">Bitte auswählen</option>
          <option v-for="contract in rules.contracts" :key="contract.id" :value="contract.id">
            {{ contract.kind === 'master' ? 'Hauptvertrag' : 'Nachtrag' }} · Version {{ contract.version }}
          </option></Select
        ></label
      >
    </template>
    <template v-if="isDocument">
      <label class="grid gap-1 font-medium"
        >Rechnungsnummer<Input
          :model-value="form.number"
          maxlength="80"
          :disabled="busy"
          @update:model-value="emit('updateField', 'number', $event ?? '')"
      /></label>
      <FilePicker label="Rechnungsdatei" accept=".pdf" :disabled="busy" @select="emit('pick', $event)" />
      <p v-if="file" class="text-muted-foreground wrap-anywhere">{{ file.name }}</p>
      <Button
        v-if="!form.document"
        variant="tinted"
        shape="pill"
        :disabled="busy || !file"
        @click="emit('upload')"
        >PDF hochladen</Button
      >
      <Alert v-else tone="success">PDF geprüft und gespeichert</Alert>
    </template>
    <label v-if="rules || form.action === 'repayment'" class="grid gap-1 font-medium"
      >{{ form.action === 'propose' ? 'Geprüfter Gesamtbetrag' : 'Betrag'
      }}<Input
        inputmode="decimal"
        :model-value="form.amount"
        :disabled="busy"
        placeholder="0,00"
        @update:model-value="emit('updateField', 'amount', $event ?? '')"
    /></label>
    <label v-if="rules || isDocument || form.action === 'repayment'" class="grid gap-1 font-medium"
      >{{ isDocument ? 'Ausstellungsdatum' : form.action === 'repayment' ? 'Zahlungseingang' : 'Fälligkeit'
      }}<Input
        type="date"
        :model-value="form.due"
        :disabled="busy"
        @update:model-value="emit('updateField', 'due', $event ?? '')"
    /></label>
    <label v-if="!isDocument && form.action !== 'acknowledge'" class="grid gap-1 font-medium"
      >{{
        form.action === 'repayment'
          ? 'Referenz (mindestens 3 Zeichen)'
          : 'Begründung (mindestens 10 Zeichen)'
      }}<Textarea
        :model-value="form.note"
        :maxlength="form.action === 'repayment' ? 200 : 1000"
        :disabled="busy"
        @update:model-value="emit('updateField', 'note', $event ?? '')"
    /></label>
    <Button
      :aria-pressed="confirmed"
      :variant="confirmed ? 'tinted' : 'outline'"
      shape="pill"
      :disabled="busy || !canSubmitCommand"
      @click="emit('toggleConfirmed')"
      >{{ confirmed ? '✓ ' : '' }}Angaben geprüft</Button
    >
    <Alert v-if="errorText" tone="destructive">{{ errorText }}</Alert>
    <div class="flex flex-wrap gap-2">
      <Button shape="pill" :disabled="busy || !confirmed || !canSubmitCommand" @click="emit('submit')">{{
        labels[form.action]
      }}</Button><Button shape="pill" :disabled="busy" variant="ghost" @click="emit('back')">Zurück</Button>
    </div>
  </div>
</template>
