<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import InfiniteSentinel from '~/components/atoms/InfiniteSentinel.vue'
import PortalFilePicker from '~/components/atoms/PortalFilePicker.vue'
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
          <UCheckbox
            class="w-full px-3 py-2 transition-colors hover:bg-card/60"
            :ui="{
              root: 'items-center',
              wrapper: 'min-w-0 flex-1',
              label: 'flex min-w-0 flex-1 items-center gap-2',
            }"
            :model-value="model.claims.includes(row.claim_id)"
            :disabled="
              !model.claims.includes(row.claim_id) &&
              ((!!quote && quote.currency !== row.currency) || model.claims.length >= 50)
            "
            @update:model-value="setClaimChecked(row.claim_id, $event === true)"
          >
            <template #label>
              <span class="min-w-0 flex-1 wrap-anywhere">{{ row.title }}</span>
              <span class="shrink-0 tabular-nums">{{ money(row.total_amount, row.currency) }}</span>
            </template>
          </UCheckbox>
        </li>
        <li v-if="visible.length > limit" aria-hidden="true">
          <InfiniteSentinel margin="120px" @visible="limit += 25" />
        </li>
      </ul>
      <p v-if="quote" class="font-semibold tabular-nums" aria-live="polite">
        {{ model.claims.length }} ausgewählt · {{ money(quote.total, quote.currency) }}
      </p>
      <label class="grid gap-1 font-medium"
        >Rechnungsnummer<UInput v-model="model.number" maxlength="80" required
      /></label>
      <label class="grid gap-1 font-medium"
        >Rechnungsdatum<UInput type="date" v-model="model.issued" required
      /></label>
      <label class="grid gap-1 font-medium"
        >Fällig am (optional)<UInput type="date" v-model="model.due" :min="model.issued"
      /></label>
      <p v-if="due" class="text-xs text-muted-foreground">
        Fälligkeit {{ due.split('-').reverse().join('.') }} · ohne Angabe 30 Kalendertage ab Rechnungsdatum
      </p>
      <UAlert
        v-else
        color="error"
        variant="subtle"
        role="alert"
        description="Prüfe Rechnungsdatum und Fälligkeit."
      />
      <PortalFilePicker
        label="Rechnungs-PDF auswählen"
        accept=".pdf"
        :disabled="busy"
        @select="emit('pick', $event)"
      />
      <UAlert v-if="pdf" color="success" variant="subtle" :description="'PDF geprüft · ' + pdf.name" />
      <template v-else-if="selected"
        ><p class="text-muted-foreground wrap-anywhere">{{ selected }}</p>
        <UButton
          color="primary"
          variant="soft"
          class="rounded-full"
          :disabled="busy"
          @click="emit('upload')"
          >{{ uploading ? 'PDF wird geprüft …' : 'PDF hochladen' }}</UButton
        ></template
      >
    </fieldset>
    <UAlert
      v-if="!pdf"
      color="info"
      variant="subtle"
      description="1. PDF hochladen → 2. Rechnung verbindlich einreichen"
    />
    <UButton
      type="submit"
      block
      class="rounded-full"
      :disabled="busy || !pdf || !quote || !due || !model.number.trim()"
      >Rechnung verbindlich einreichen</UButton
    >
  </form>
  <UEmpty
    v-else
    icon="i-lucide-receipt-text"
    title="Keine abrechenbaren Aufträge"
    description="Aktuell gibt es keine abrechenbaren Aufträge für eine reguläre Rechnung."
  />
</template>
