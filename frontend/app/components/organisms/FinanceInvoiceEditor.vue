<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import { ReceiptText } from 'lucide-vue-next'
import Alert from '~/components/ui/Alert.vue'
import Button from '~/components/ui/Button.vue'
import Checkbox from '~/components/ui/Checkbox.vue'
import EmptyState from '~/components/ui/EmptyState.vue'
import Input from '~/components/ui/Input.vue'
import FilePicker from '~/components/ui/FilePicker.vue'
import InfiniteSentinel from '~/components/atoms/InfiniteSentinel.vue'
import SearchField from '~/components/atoms/SearchField.vue'
import { money } from '~/lib/finance'
import { dueDate, invoiceQuote, type InvoiceDraft, type InvoicePDF } from '~/lib/finance-actions'
import type { Earning } from '~/lib/finance-details'
const props = defineProps<{
  choices: Earning[]
  pdf?: InvoicePDF
  busy: boolean
  selected?: string
  uploading: boolean
}>()
const emit = defineEmits<{ pick: [file: File]; upload: []; submit: [] }>()
const model = defineModel<InvoiceDraft>({ required: true })
const quote = computed(() => invoiceQuote(props.choices, model.value.claims))
const due = computed(() => dueDate(model.value.issued, model.value.due))
const search = ref('')
const limit = ref(25)
watch(search, () => {
  limit.value = 25
})
const visible = computed(() =>
  props.choices.filter((item) => item.title.toLowerCase().includes(search.value.trim().toLowerCase())),
)
function setClaimChecked(id: string, checked: boolean) {
  const claims = checked
    ? model.value.claims.includes(id)
      ? model.value.claims
      : [...model.value.claims, id]
    : model.value.claims.filter((c) => c !== id)
  model.value = { ...model.value, claims }
}
</script>
<template>
  <form v-if="choices.length" class="space-y-5 text-sm" @submit.prevent="emit('submit')">
    <fieldset :disabled="busy" class="min-w-0 space-y-3">
      <legend class="font-semibold">Abrechenbare Aufträge</legend>
      <p class="text-muted-foreground">
        Wähle bis zu 50 Aufträge in derselben Währung. Serienabrechnungen sind ausgeschlossen.
      </p>
      <SearchField
        v-if="choices.length > 10"
        label="Abrechenbare Aufträge suchen"
        v-model="search"
        placeholder="Auftrag suchen"
      />
      <ul
        class="max-h-60 divide-y divide-hairline/80 overflow-y-auto rounded-xl border border-hairline bg-surface-muted/40"
      >
        <li v-for="row in visible.slice(0, limit)" :key="row.claim_id">
          <Checkbox
            class="w-full px-3 py-2 transition-colors hover:bg-card/60 [&>span:last-child]:flex [&>span:last-child]:min-w-0 [&>span:last-child]:flex-1 [&>span:last-child]:items-center [&>span:last-child]:gap-2"
            :model-value="model.claims.includes(row.claim_id)"
            :disabled="
              !model.claims.includes(row.claim_id) &&
              ((!!quote && quote.currency !== row.currency) || model.claims.length >= 50)
            "
            @update:model-value="setClaimChecked(row.claim_id, $event)"
          >
            <span class="min-w-0 flex-1 wrap-anywhere">{{ row.title }}</span>
            <span class="shrink-0 tabular-nums">{{ money(row.total_amount, row.currency) }}</span>
          </Checkbox>
        </li>
        <li v-if="visible.length > limit" aria-hidden="true">
          <InfiniteSentinel margin="120px" @visible="limit += 25" />
        </li>
      </ul>
      <p v-if="quote" class="font-semibold tabular-nums" aria-live="polite">
        {{ model.claims.length }} ausgewählt · {{ money(quote.total, quote.currency) }}
      </p>
      <label class="grid gap-1 font-medium"
        >Rechnungsnummer<Input v-model="model.number" maxlength="80" required
      /></label>
      <label class="grid gap-1 font-medium"
        >Rechnungsdatum<Input type="date" v-model="model.issued" required
      /></label>
      <label class="grid gap-1 font-medium"
        >Fällig am (optional)<Input type="date" v-model="model.due" :min="model.issued"
      /></label>
      <p v-if="due" class="text-xs text-muted-foreground">
        Fälligkeit {{ due.split('-').reverse().join('.') }} · ohne Angabe 30 Kalendertage ab Rechnungsdatum
      </p>
      <Alert v-else tone="destructive">Prüfe Rechnungsdatum und Fälligkeit.</Alert>
      <FilePicker
        label="Rechnungs-PDF auswählen"
        accept=".pdf"
        :disabled="busy"
        @select="emit('pick', $event)"
      />
      <Alert v-if="pdf" tone="success">PDF geprüft · {{ pdf.name }}</Alert>
      <template v-else-if="selected"
        ><p class="text-muted-foreground wrap-anywhere">{{ selected }}</p>
        <Button variant="tinted" shape="pill" :disabled="busy" @click="emit('upload')">{{
          uploading ? 'PDF wird geprüft …' : 'PDF hochladen'
        }}</Button></template
      >
    </fieldset>
    <Alert v-if="!pdf" tone="info">1. PDF hochladen → 2. Rechnung verbindlich einreichen</Alert>
    <Button
      type="submit"
      shape="pill"
      class="w-full"
      :disabled="busy || !pdf || !quote || !due || !model.number.trim()"
      >Rechnung verbindlich einreichen</Button
    >
  </form>
  <EmptyState
    v-else
    :icon="ReceiptText"
    title="Keine abrechenbaren Aufträge"
    message="Aktuell gibt es keine abrechenbaren Aufträge für eine reguläre Rechnung."
  />
</template>
