<script setup lang="ts">
import { computed } from 'vue'
import {
  changeRights,
  changeIssue,
  proposed,
  rateLabels,
  type ChangeForm,
  type Original,
} from '~/lib/assignment-changes'
import { shortInstant, type commandFailure } from '~/lib/review-command'
import { fromSelectValue, selectItem, toSelectValue } from '~/lib/select-items'
import { money } from '../../../shared/courses/dates'
import CourseSessionFields from '~/components/molecules/CourseSessionFields.vue'
import ReviewStatus from '~/components/molecules/ReviewStatus.vue'
import FieldLabel from '~/components/atoms/FieldLabel.vue'
const props = defineProps<{
  item: Original
  manage: boolean
  stale: boolean
  busy: boolean
  failure?: ReturnType<typeof commandFailure>
}>()
defineEmits<{ close: []; save: []; refresh: [] }>()
const form = defineModel<ChangeForm>({ required: true })
const rights = computed(() => changeRights(props.item, props.manage))
const source = computed(() => proposed(props.item))
const issue = computed(() => changeIssue(props.item, form.value, props.manage))
const locked = computed(
  () => props.busy || props.stale || !!(props.failure && props.failure.key !== 'invalid'),
)
const frozen = computed(() =>
  rights.value.shared || form.value.mode === 'correction'
    ? source.value.sessions.flatMap((v, i) => (Date.parse(v.starts_at) <= Date.now() ? [String(i)] : []))
    : [],
)
const modeItems = computed(() => {
  const items: Array<{ label: string; value: ChangeForm['mode'] }> = [
    { label: 'Änderung vorschlagen', value: 'general' },
  ]
  if (rights.value.fee) items.push({ label: 'Honorar korrigieren', value: 'fee' })
  if (rights.value.correction) items.push({ label: 'Termine korrigieren', value: 'correction' })
  if (rights.value.retire) items.push({ label: 'Einzeltermin streichen', value: 'retire' })
  return items
})
const retireItems = computed(() => [
  selectItem('Termin auswählen', ''),
  ...(props.item.retirement_candidates ?? []).map((slot) =>
    selectItem(
      `${shortInstant(slot.starts_at, source.value.time_zone)} · ${
        source.value.currency
          ? money(slot.proposed_total_amount, source.value.currency, 'de')
          : 'Termin streichen'
      }`,
      slot.session_id,
    ),
  ),
])
const rateItems = (Object.entries(rateLabels) as Array<[keyof typeof rateLabels, string]>).map(
  ([value, label]) => ({ label, value }),
)
</script>
<template>
  <UModal
    open
    title="Änderung vorbereiten"
    :description="source.title"
    :dismissible="!busy"
    :ui="{ content: 'max-h-[92dvh] w-[min(52rem,calc(100%-2rem))] sm:max-w-none' }"
    @update:open="
      (open) => {
        if (!open && !busy) $emit('close')
      }
    "
  >
    <template #body>
      <form id="change-draft" class="grid gap-4" @submit.prevent="!issue && !busy && !stale && $emit('save')">
        <p v-if="stale" role="alert">Diese Version wurde geändert. Lade den aktuellen Stand.</p>
        <fieldset :disabled="locked" class="grid min-w-0 gap-4">
          <FieldLabel
            v-if="!('proposed' in item) && (rights.retire || rights.fee || rights.correction)"
            label="Art der Änderung"
          >
            <USelect v-model="form.mode" :items="modeItems" value-key="value" label-key="label" />
          </FieldLabel>
          <FieldLabel label="Begründung" hint="5 bis 2.000 Zeichen"
            ><UTextarea v-model="form.reason" minlength="5" maxlength="2000" required
          /></FieldLabel>
          <FieldLabel v-if="form.mode === 'retire'" label="Unterrichtseinheit">
            <USelect
              :model-value="toSelectValue(form.retire)"
              :items="retireItems"
              value-key="value"
              label-key="label"
              required
              @update:model-value="form.retire = fromSelectValue($event)"
            />
          </FieldLabel>
          <template v-if="form.mode === 'general'">
            <UCheckbox
              v-if="!rights.shared"
              :model-value="form.cancel"
              :disabled="locked"
              label="Auftrag stornieren"
              @update:model-value="form.cancel = $event === true"
            />
            <FieldLabel
              v-if="rights.location"
              :label="source.delivery_type === 'online' ? 'Besprechungslink' : 'Veranstaltungsort'"
              ><UInput v-model="form.location" maxlength="500" autocomplete="off"
            /></FieldLabel>
            <FieldLabel v-if="!rights.shared" label="Leistungsumfang"
              ><UTextarea v-model="form.scope" maxlength="12000"
            /></FieldLabel>
            <FieldLabel v-if="rights.commercial" label="Konditionen"
              ><UTextarea v-model="form.terms" maxlength="12000"
            /></FieldLabel>
          </template>
          <CourseSessionFields
            v-if="
              form.mode === 'correction' ||
              (form.mode === 'general' && rights.schedule && (rights.shared || !form.cancel))
            "
            v-model="form.slots"
            :time-zone="source.time_zone"
            :locked-ids="frozen"
          />
          <template v-if="form.mode === 'fee' || (form.mode === 'general' && rights.price)">
            <FieldLabel v-if="form.mode === 'fee' || !rights.shared" label="Honorarart"
              ><USelect v-model="form.unit" :items="rateItems" value-key="value" label-key="label"
            /></FieldLabel>
            <FieldLabel v-if="form.mode !== 'fee' || form.unit !== 'fixed_total'" label="Honorarsatz"
              ><UInput v-model="form.amount" inputmode="decimal" required
            /></FieldLabel>
            <FieldLabel :label="'Gesamtbetrag ' + (source.currency ?? '')"
              ><UInput v-model="form.total" inputmode="decimal" required
            /></FieldLabel>
          </template>
        </fieldset>
        <p v-if="issue && form.reason" role="status" class="text-sm text-danger">{{ issue }}</p>
        <ReviewStatus :failure="failure" :busy="busy" @reload="$emit('refresh')" />
      </form>
    </template>
    <template #footer
      ><div class="flex flex-wrap justify-end gap-2">
        <UButton
          color="neutral"
          variant="outline"
          class="rounded-full"
          :disabled="busy"
          @click="$emit('close')"
          >Abbrechen</UButton
        >
        <UButton
          v-if="stale"
          color="primary"
          variant="solid"
          class="rounded-full"
          :disabled="busy"
          @click="$emit('refresh')"
          >Aktualisieren</UButton
        >
        <UButton
          v-else
          type="submit"
          form="change-draft"
          color="primary"
          variant="solid"
          class="rounded-full"
          :disabled="!!issue || busy || (locked && failure?.key !== 'uncertain')"
          >{{ failure?.key === 'uncertain' ? 'Erneut versuchen' : 'Entwurf speichern' }}</UButton
        >
      </div></template
    >
  </UModal>
</template>
