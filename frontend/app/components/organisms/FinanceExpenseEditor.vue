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
import FilePicker from '~/components/ui/FilePicker.vue'
import Input from '~/components/ui/Input.vue'
import Button from '~/components/ui/Button.vue'
import Textarea from '~/components/ui/Textarea.vue'
import Select from '~/components/ui/Select.vue'
const props = defineProps<{ busy: boolean; error: string }>()
const editor = defineModel<ExpenseEditor>({ required: true })
const emit = defineEmits<{ upload: [file: File]; save: []; download: [] }>()
const draft = computed(() => editor.value.draft)
const sessions = computed(
  () => editor.value.options.find((item) => item.claim_id === draft.value.claim)?.sessions ?? [],
)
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
        <Button variant="outline" @click="emit('download')">Bisherigen Beleg laden</Button>
      </template>
      <template v-if="draft.action === 'submit' || draft.action === 'resubmit'">
        <label class="block"
          >Auftrag<Select v-model="draft.claim" required :disabled="!!editor.row"
            ><option value="">Bitte wählen</option>
            <option v-for="o in editor.options" :key="o.claim_id" :value="o.claim_id">
              {{ o.title }}
            </option></Select
          ></label
        >
        <p v-if="!editor.options.length">Keine passenden Aufträge verfügbar.</p>
        <label v-if="sessions.length" class="block"
          >Termin<Select v-model="draft.session"
            ><option value="">Ohne Termin</option>
            <option v-for="s in sessions" :key="s.id" :value="s.id">
              {{ new Date(s.starts_at).toLocaleString('de-DE') }}
            </option></Select
          ></label
        >
        <label class="block"
          >Kategorie<Select v-model="draft.category"
            ><option v-for="item in expenseCategories" :key="item" :value="item">
              {{ expenseNames[item] }}
            </option></Select
          ></label
        >
        <label class="block">Belegdatum<Input v-model="draft.spent" type="date" required /></label>
        <label class="block"
          >Währung<Select v-model="draft.currency"
            ><option v-for="item in financeCurrencies" :key="item">{{ item }}</option></Select
          ></label
        >
        <label class="block">Betrag<Input v-model="draft.amount" inputmode="decimal" required /></label>
        <label class="block"
          >Beschreibung<Textarea v-model="draft.description" maxlength="1000" required
        /></label>
        <p>Beleg als PDF, PNG, JPEG oder WebP bis 10 MiB</p>
        <FilePicker
          label="Beleg hochladen"
          :accept="expenseReceiptFiles"
          :disabled="busy || !draft.claim"
          @select="emit('upload', $event)"
        />
        <p v-if="draft.receipt" class="break-words">Beleg · {{ draft.name }}</p>
      </template>
      <template v-else>
        <label class="block"
          >Aktion<Select v-model="draft.action"
            ><option v-for="item in editor.actions" :key="item" :value="item">
              {{ actionNames[item] }}
            </option></Select
          ></label
        >
        <label v-if="draft.action === 'approve'" class="block"
          >Freigabebetrag ({{ draft.currency }})<Input v-model="draft.amount" inputmode="decimal" required
        /></label>
        <label v-if="editor.row?.state === 'submitted'" class="block"
          >Begründung (bei Kürzung, Korrektur oder Ablehnung erforderlich)<Textarea
            v-model="draft.note"
            maxlength="1000"
        /></label>
        <label v-if="draft.action === 'approve' || draft.action === 'link'" class="block"
          >Rechnung<Select v-model="draft.invoice"
            ><option value="">Ohne Rechnung</option>
            <option v-for="invoice in editor.invoices" :key="invoice.id" :value="invoice.id">
              {{ invoice.number }}
            </option></Select
          ></label
        >
        <template v-if="draft.action === 'reimburse'">
          <p v-if="editor.row?.approved_amount">
            Erstattung · {{ money(editor.row.approved_amount, editor.row.currency) }}
          </p>
          <label class="block"
            >Zahlungsdatum<Input v-model="draft.paid" type="date" :min="editor.row?.spent_on" required
          /></label>
          <label class="block"
            >Zahlungsreferenz<Input v-model="draft.reference" maxlength="200" required
          /></label>
        </template>
      </template>
      <p v-if="error" role="alert">{{ error }}</p>
      <Button v-if="!checked" :disabled="!valid || busy" @click="checked = true">{{
        actionNames[draft.action]
      }}</Button>
      <Button v-else type="submit" :disabled="!valid || busy"
        >{{ actionNames[draft.action] }} bestätigen</Button
      >
    </fieldset>
  </form>
</template>
