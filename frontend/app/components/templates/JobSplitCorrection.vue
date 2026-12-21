<script setup lang="ts">
import { ref, watch, computed } from 'vue'
import { useScopedAction } from '~/composables/useScopedAction'
import { splitSnapshot, splitAdjustment, saveSplit, type SplitDraft } from '~/lib/job-split'
import { money } from '~/lib/finance'
import Button from '~/components/ui/Button.vue'
import Input from '~/components/ui/Input.vue'
import Textarea from '~/components/ui/Textarea.vue'
import Select from '~/components/ui/Select.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
const props = defineProps<{ jobId: string; claimId: string }>()
const emit = defineEmits<{ saved: [] }>()
const open = ref(false),
  draft = ref<SplitDraft>(),
  checked = ref(false)
const { run, state, retry, data, error, busy } = useScopedAction(
  () => (open.value ? props.jobId + props.claimId : undefined),
  (rpc) => splitSnapshot(rpc, props.jobId, props.claimId),
)
watch(
  data,
  (value) =>
    (draft.value = value
      ? {
          rate: value.netRate.toFixed(2),
          total: value.netTotal.toFixed(2),
          share: '',
          mode: 'net',
          reason: '',
        }
      : undefined),
)
watch(draft, () => (checked.value = false), { deep: true })
watch(
  () => draft.value?.mode,
  () => {
    if (draft.value) draft.value.share = ''
  },
)
const quote = computed(() => draft.value && data.value && splitAdjustment(data.value, draft.value))
const changed = computed(
  () =>
    quote.value &&
    (quote.value.amount !== data.value?.netRate || quote.value.total_amount !== data.value?.netTotal),
)
function save() {
  const d = draft.value
  if (!checked.value || !d || !changed.value) return
  void run(
    (rpc, s, key) => saveSplit(rpc, s, d, key),
    () => {
      open.value = false
      emit('saved')
    },
  )
}
</script>
<template>
  <Button v-if="!open" variant="outline" @click="open = true">Honoraraufteilung korrigieren</Button>
  <section v-else class="space-y-2 border-t pt-3">
    <h4 class="font-medium">Honoraraufteilung korrigieren</h4>
    <p>Der vereinbarte Kundenpreis bleibt unverändert. Die Korrektur wird dokumentiert.</p>
    <AsyncState v-if="!data || !draft" :state="state" @retry="retry++" />
    <fieldset v-else :disabled="busy" class="space-y-2">
      <p>
        Kundenpreis {{ money(data.gross.total_amount, data.gross.currency) }} · bisheriges Honorar
        {{ money(data.netTotal, data.gross.currency) }}
      </p>
      <label class="block"
        >Berechnung<Select v-model="draft.mode"
          ><option value="net">Honorar direkt</option>
          <option value="percent">Plattformanteil in Prozent</option>
          <option value="fixed">Fester Plattformanteil</option></Select
        ></label
      >
      <template v-if="draft.mode === 'net'">
        <label v-if="!data.fixed" class="block"
          >Satz je Einheit<Input v-model="draft.rate" inputmode="decimal"
        /></label>
        <label class="block">Gesamthonorar<Input v-model="draft.total" inputmode="decimal" /></label>
      </template>
      <label v-else class="block"
        >Plattformanteil ({{ draft.mode === 'percent' ? '%' : data.gross.currency }})<Input
          v-model="draft.share"
          inputmode="decimal"
      /></label>
      <p v-if="quote">
        Neues Honorar {{ money(quote.total_amount, data.gross.currency) }}
        <span v-if="!data.fixed">· je Einheit {{ money(quote.amount, data.gross.currency) }}</span>
      </p>
      <p v-else>Das Honorar muss positiv sein und darf den Kundenpreis nicht übersteigen.</p>
      <label class="block"
        >Grund der Korrektur<Textarea v-model="draft.reason" minlength="5" maxlength="2000"
      /></label>
      <p v-if="error" role="alert">{{ error }}</p>
      <Button v-if="!checked" :disabled="!changed || draft.reason.trim().length < 5" @click="checked = true"
        >Korrektur prüfen</Button
      >
      <Button v-else @click="save">Korrektur bestätigen</Button>
    </fieldset>
    <Button variant="outline" :disabled="busy" @click="open = false">Abbrechen</Button>
  </section>
</template>
