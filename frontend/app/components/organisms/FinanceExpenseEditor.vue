<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import {
  expenseCategories,
  expenseNames,
  actionNames,
  expensePayload,
  type ExpenseEditor,
} from '~/lib/finance-expenses'
import { financeCurrencies, money } from '~/lib/finance'
import { expenseReceiptFiles } from '~/lib/document-upload'
import { fromSelectValue, selectItem, toSelectValue } from '~/lib/select-items'
import PortalFilePicker from '~/components/atoms/PortalFilePicker.vue'
defineProps<{ busy: boolean; error: string }>()
const editor = defineModel<ExpenseEditor>({ required: true })
const emit = defineEmits<{ upload: [file: File]; save: []; download: [] }>()
const draft = computed(() => editor.value.draft)
const sessions = computed(
  () => editor.value.options.find((item) => item.claim_id === draft.value.claim)?.sessions ?? [],
)
const claimItems = computed(() => [
  selectItem('Bitte wählen', ''),
  ...editor.value.options.map((o) => selectItem(o.title, o.claim_id)),
])
const sessionItems = computed(() => [
  selectItem('Ohne Termin', ''),
  ...sessions.value.map((s) => selectItem(new Date(s.starts_at).toLocaleString('de-DE'), s.id)),
])
const categoryItems = expenseCategories.map((item) => ({ label: expenseNames[item], value: item }))
const currencyItems = financeCurrencies.map((item) => ({ label: item, value: item }))
const actionItems = computed(() =>
  editor.value.actions.map((item) => ({ label: actionNames[item], value: item })),
)
const invoiceItems = computed(() => [
  selectItem('Ohne Rechnung', ''),
  ...editor.value.invoices.map((invoice) => selectItem(invoice.number, invoice.id)),
])
const checked = ref(false)
watch(
  () => draft.value.claim,
  () => (draft.value.session = ''),
)
watch(draft, () => (checked.value = false), { deep: true })
const valid = computed(() => {
  try {
    expensePayload(editor.value)
    return true
  } catch {
    return false
  }
})
</script>
<template>
  <form class="space-y-3 text-sm" @submit.prevent="valid && checked && !busy && emit('save')">
    <fieldset :disabled="busy" class="space-y-3">
      <template v-if="editor.row">
        <p>{{ editor.row.title }} · {{ money(editor.row.requested_amount, editor.row.currency) }}</p>
        <p class="whitespace-pre-line break-words">{{ editor.row.description }}</p>
        <p v-if="editor.row.review_note">{{ editor.row.review_note }}</p>
        <UButton type="button" color="neutral" variant="outline" @click="emit('download')"
          >Bisherigen Beleg laden</UButton
        >
      </template>
      <template v-if="draft.action === 'submit' || draft.action === 'resubmit'">
        <label class="block"
          >Auftrag<USelect
            :model-value="toSelectValue(draft.claim)"
            :items="claimItems"
            value-key="value"
            label-key="label"
            required
            :disabled="!!editor.row"
            @update:model-value="draft.claim = fromSelectValue($event)"
        /></label>
        <p v-if="!editor.options.length">Keine passenden Aufträge verfügbar.</p>
        <label v-if="sessions.length" class="block"
          >Termin<USelect
            :model-value="toSelectValue(draft.session)"
            :items="sessionItems"
            value-key="value"
            label-key="label"
            @update:model-value="draft.session = fromSelectValue($event)"
        /></label>
        <label class="block"
          >Kategorie<USelect
            v-model="draft.category"
            :items="categoryItems"
            value-key="value"
            label-key="label"
        /></label>
        <label class="block">Belegdatum<UInput v-model="draft.spent" type="date" required /></label>
        <label class="block"
          >Währung<USelect
            v-model="draft.currency"
            :items="currencyItems"
            value-key="value"
            label-key="label"
        /></label>
        <label class="block">Betrag<UInput v-model="draft.amount" inputmode="decimal" required /></label>
        <label class="block"
          >Beschreibung<UTextarea v-model="draft.description" maxlength="1000" required
        /></label>
        <p>Beleg als PDF, PNG, JPEG oder WebP bis 10 MiB</p>
        <PortalFilePicker
          label="Beleg hochladen"
          :accept="expenseReceiptFiles"
          :disabled="busy || !draft.claim"
          @select="emit('upload', $event)"
        />
        <p v-if="draft.receipt" class="break-words">Beleg · {{ draft.name }}</p>
      </template>
      <template v-else>
        <label class="block"
          >Aktion<USelect v-model="draft.action" :items="actionItems" value-key="value" label-key="label"
        /></label>
        <label v-if="draft.action === 'approve'" class="block"
          >Freigabebetrag ({{ draft.currency }})<UInput v-model="draft.amount" inputmode="decimal" required
        /></label>
        <label v-if="editor.row?.state === 'submitted'" class="block"
          >Begründung (bei Kürzung, Korrektur oder Ablehnung erforderlich)<UTextarea
            v-model="draft.note"
            maxlength="1000"
        /></label>
        <label v-if="draft.action === 'approve' || draft.action === 'link'" class="block"
          >Rechnung<USelect
            :model-value="toSelectValue(draft.invoice)"
            :items="invoiceItems"
            value-key="value"
            label-key="label"
            @update:model-value="draft.invoice = fromSelectValue($event)"
        /></label>
        <template v-if="draft.action === 'reimburse'">
          <p v-if="editor.row?.approved_amount">
            Erstattung · {{ money(editor.row.approved_amount, editor.row.currency) }}
          </p>
          <label class="block"
            >Zahlungsdatum<UInput v-model="draft.paid" type="date" :min="editor.row?.spent_on" required
          /></label>
          <label class="block"
            >Zahlungsreferenz<UInput v-model="draft.reference" maxlength="200" required
          /></label>
        </template>
      </template>
      <p v-if="error" role="alert">{{ error }}</p>
      <UButton v-if="!checked" type="button" :disabled="!valid || busy" @click="checked = true">{{
        actionNames[draft.action]
      }}</UButton>
      <UButton v-else type="submit" :disabled="!valid || busy"
        >{{ actionNames[draft.action] }} bestätigen</UButton
      >
    </fieldset>
  </form>
</template>
