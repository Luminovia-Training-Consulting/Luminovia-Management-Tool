<script setup lang="ts">
import { computed, ref } from 'vue'
import {
  draftFor,
  draftValues,
  outcomes,
  type DeliverySession,
  type DeliveryAction,
} from '~/lib/session-delivery'
import Alert from '~/components/ui/Alert.vue'
import Button from '~/components/ui/Button.vue'
import Input from '~/components/ui/Input.vue'
import Textarea from '~/components/ui/Textarea.vue'
import Select from '~/components/ui/Select.vue'
const props = defineProps<{ item: DeliverySession; disabled: boolean }>()
const emit = defineEmits<{ change: [action: DeliveryAction] }>()
const initial = draftValues(props.item)
const form = ref({ ...initial })
const note = ref('')
const pending = ref<DeliveryAction>()
const invalid = ref(false)
const dirty = computed(() => JSON.stringify(form.value) !== JSON.stringify(initial))
const labels = {
  submit: 'Nachweis einreichen',
  confirm: 'Nachweis bestätigen',
  dispute: 'Beanstanden',
  request_correction: 'Korrektur anfordern',
  customer_confirm: 'Als Firma bestätigen',
  draft: 'Entwurf speichern',
}
function draft() {
  try {
    const values = draftFor(props.item, form.value)
    invalid.value = false
    emit('change', { kind: 'draft', draft: values })
  } catch {
    invalid.value = true
  }
}
</script>
<template>
  <fieldset class="grid min-w-0 gap-4 text-sm" :disabled="disabled">
    <div v-if="pending" class="grid gap-3">
      <h3 class="font-semibold">{{ labels[pending.kind] }}?</h3>
      <p v-if="'note' in pending" class="wrap-anywhere">{{ pending.note }}</p>
      <div class="flex flex-wrap gap-2">
        <Button @click="emit('change', pending)">Verbindlich bestätigen</Button
        ><Button variant="outline" @click="pending = undefined">Abbrechen</Button>
      </div>
    </div>
    <template v-else>
      <form v-if="item.can_edit" class="grid min-w-0 gap-3" @submit.prevent="draft">
        <label class="grid gap-1 text-sm"
          >Ergebnis<Select v-model="form.outcome"
            ><option v-for="(label, key) in outcomes" :key="key" :value="key">{{ label }}</option></Select
          ></label
        >
        <template v-if="form.outcome !== 'cancelled'">
          <p>Unterrichtszeiten in der Ortszeit dieses Geräts</p>
          <div class="grid gap-3 md:grid-cols-2">
            <label class="grid gap-1 text-sm"
              >Beginn<Input type="datetime-local" v-model="form.start" required /></label
            ><label class="grid gap-1 text-sm"
              >Ende<Input type="datetime-local" v-model="form.end" required
            /></label>
          </div>
        </template>
        <label class="grid gap-1 text-sm"
          >Notizen<Textarea v-model="form.notes" maxlength="4000" :required="form.outcome !== 'completed'"
        /></label>
        <label v-if="item.submission" class="grid gap-1 text-sm"
          >Korrekturgrund<Textarea v-model="form.correction_reason" maxlength="1000" minlength="5" required
        /></label>
        <Alert v-if="invalid" tone="destructive">
          Bitte Zeiten prüfen (höchstens 24 Stunden). Abweichungen und Korrekturen erfordern mindestens fünf
          Zeichen Begründung.
        </Alert>
        <div class="flex flex-wrap gap-2">
          <Button type="submit">Entwurf speichern</Button
          ><Button
            v-if="item.status === 'draft' && item.draft && 'outcome' in item.draft"
            :disabled="dirty"
            variant="outline"
            @click="pending = { kind: 'submit' }"
            >Nachweis einreichen</Button
          >
        </div>
      </form>
      <label v-if="item.can_review" class="grid gap-1 text-sm"
        >Prüfvermerk<Textarea maxlength="2000" v-model="note"
      /></label>
      <div class="flex flex-wrap gap-2">
        <template v-if="item.can_review"
          ><Button v-if="item.status === 'submitted'" @click="pending = { kind: 'confirm', note }"
            >Nachweis bestätigen</Button
          >
          <Button
            v-for="key in ['request_correction', 'dispute'] as const"
            :key="key"
            variant="outline"
            :disabled="note.trim().length < 5"
            @click="pending = { kind: key, note }"
            >{{ labels[key] }}</Button
          >
        </template>
        <Button
          v-if="item.can_customer_confirm && !item.customer_confirmed"
          @click="pending = { kind: 'customer_confirm' }"
          >Als Firma bestätigen</Button
        >
      </div></template
    >
  </fieldset>
</template>
