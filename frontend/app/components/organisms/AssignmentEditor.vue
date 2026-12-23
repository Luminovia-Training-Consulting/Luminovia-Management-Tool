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
import { money } from '../../../shared/courses/dates'
import CourseSessionFields from '~/components/molecules/CourseSessionFields.vue'
import Dialog from '~/components/ui/Dialog.vue'
import ReviewStatus from '~/components/molecules/ReviewStatus.vue'
import FieldLabel from '~/components/atoms/FieldLabel.vue'
import Button from '~/components/ui/Button.vue'
import Input from '~/components/ui/Input.vue'
import Textarea from '~/components/ui/Textarea.vue'
import Checkbox from '~/components/ui/Checkbox.vue'
import Select from '~/components/ui/Select.vue'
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
</script>
<template>
  <Dialog
    open
    title="Änderung vorbereiten"
    :description="source.title"
    class="max-h-[92dvh] w-[min(52rem,calc(100%-2rem))]"
    @update:open="
      (open) => {
        if (!open && !busy) $emit('close')
      }
    "
  >
    <form id="change-draft" class="grid gap-4" @submit.prevent="!issue && !busy && !stale && $emit('save')">
      <p v-if="stale" role="alert">Diese Version wurde geändert. Lade den aktuellen Stand.</p>
      <fieldset :disabled="locked" class="grid gap-4 min-w-0">
        <FieldLabel
          v-if="!('proposed' in item) && (rights.retire || rights.fee || rights.correction)"
          label="Art der Änderung"
        >
          <Select v-model="form.mode"
            ><option value="general">Änderung vorschlagen</option>
            <option v-if="rights.fee" value="fee">Honorar korrigieren</option>
            <option v-if="rights.correction" value="correction">Termine korrigieren</option>
            <option v-if="rights.retire" value="retire">Einzeltermin streichen</option></Select
          >
        </FieldLabel>
        <FieldLabel label="Begründung" hint="5 bis 2.000 Zeichen"
          ><Textarea v-model="form.reason" minlength="5" maxlength="2000" required
        /></FieldLabel>
        <FieldLabel v-if="form.mode === 'retire'" label="Unterrichtseinheit">
          <Select v-model="form.retire" required
            ><option value="">Termin auswählen</option>
            <option
              v-for="slot in item.retirement_candidates"
              :key="slot.session_id"
              :value="slot.session_id"
            >
              {{ shortInstant(slot.starts_at, source.time_zone) }} ·
              {{
                source.currency
                  ? money(slot.proposed_total_amount, source.currency, 'de')
                  : 'Termin streichen'
              }}
            </option>
          </Select></FieldLabel
        >
        <template v-if="form.mode === 'general'">
          <Checkbox v-if="!rights.shared" v-model="form.cancel" :disabled="locked"
            >Auftrag stornieren</Checkbox
          >
          <FieldLabel
            v-if="rights.location"
            :label="source.delivery_type === 'online' ? 'Besprechungslink' : 'Veranstaltungsort'"
            ><Input v-model="form.location" maxlength="500" autocomplete="off"
          /></FieldLabel>
          <FieldLabel v-if="!rights.shared" label="Leistungsumfang"
            ><Textarea v-model="form.scope" maxlength="12000"
          /></FieldLabel>
          <FieldLabel v-if="rights.commercial" label="Konditionen"
            ><Textarea v-model="form.terms" maxlength="12000"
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
            ><Select v-model="form.unit"
              ><option v-for="(label, key) in rateLabels" :key="key" :value="key">{{ label }}</option></Select
            ></FieldLabel
          >
          <FieldLabel v-if="form.mode !== 'fee' || form.unit !== 'fixed_total'" label="Honorarsatz"
            ><Input v-model="form.amount" inputmode="decimal" required
          /></FieldLabel>
          <FieldLabel :label="'Gesamtbetrag ' + (source.currency ?? '')"
            ><Input v-model="form.total" inputmode="decimal" required
          /></FieldLabel>
        </template>
      </fieldset>
      <p v-if="issue && form.reason" role="status" class="text-sm text-danger">{{ issue }}</p>
      <ReviewStatus :failure="failure" :busy="busy" @reload="$emit('refresh')" />
    </form>
    <template #footer
      ><div class="flex flex-wrap justify-end gap-2">
        <Button variant="outline" shape="pill" :disabled="busy" @click="$emit('close')">Abbrechen</Button>
        <Button v-if="stale" shape="pill" :disabled="busy" @click="$emit('refresh')">Aktualisieren</Button>
        <Button
          v-else
          type="submit"
          form="change-draft"
          shape="pill"
          :disabled="!!issue || busy || (locked && failure?.key !== 'uncertain')"
          >{{ failure?.key === 'uncertain' ? 'Erneut versuchen' : 'Entwurf speichern' }}</Button
        >
      </div></template
    >
  </Dialog>
</template>
