<script setup lang="ts">
import { computed, ref } from 'vue'
import { fromSelectValue, selectItem, toSelectValue, type PortalSelectItem } from '~/lib/select-items'
import {
  draftFor,
  draftValues,
  outcomes,
  type DeliverySession,
  type DeliveryAction,
} from '~/lib/session-delivery'

const props = defineProps<{ item: DeliverySession; disabled: boolean }>()
const emit = defineEmits<{ change: [action: DeliveryAction] }>()
const initial = draftValues(props.item)
const form = ref({ ...initial })
const note = ref('')
const pending = ref<DeliveryAction>()
const invalid = ref(false)
const dirty = computed(() => JSON.stringify(form.value) !== JSON.stringify(initial))
const outcomeItems: PortalSelectItem[] = Object.entries(outcomes).map(([key, label]) =>
  selectItem(label, key),
)
const labels = {
  submit: 'Nachweis einreichen',
  confirm: 'Nachweis bestätigen',
  dispute: 'Beanstanden',
  request_correction: 'Korrektur anfordern',
  customer_confirm: 'Als Firma bestätigen',
  draft: 'Entwurf speichern',
}
function onOutcomeChange(value: unknown) {
  const next = fromSelectValue(value)
  if (Object.hasOwn(outcomes, next)) form.value.outcome = next as keyof typeof outcomes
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
        <UButton type="button" color="primary" variant="solid" @click="emit('change', pending)">
          Verbindlich bestätigen
        </UButton>
        <UButton type="button" color="neutral" variant="outline" @click="pending = undefined">
          Abbrechen
        </UButton>
      </div>
    </div>
    <template v-else>
      <form v-if="item.can_edit" class="grid min-w-0 gap-3" @submit.prevent="draft">
        <label class="grid gap-1 text-sm">
          Ergebnis
          <USelect
            :model-value="toSelectValue(form.outcome)"
            :items="outcomeItems"
            class="w-full"
            @update:model-value="onOutcomeChange"
          />
        </label>
        <template v-if="form.outcome !== 'cancelled'">
          <p>Unterrichtszeiten in der Ortszeit dieses Geräts</p>
          <div class="grid gap-3 md:grid-cols-2">
            <label class="grid gap-1 text-sm">
              Beginn
              <UInput
                type="datetime-local"
                :model-value="form.start"
                required
                class="w-full"
                @update:model-value="form.start = String($event ?? '')"
              />
            </label>
            <label class="grid gap-1 text-sm">
              Ende
              <UInput
                type="datetime-local"
                :model-value="form.end"
                required
                class="w-full"
                @update:model-value="form.end = String($event ?? '')"
              />
            </label>
          </div>
        </template>
        <label class="grid gap-1 text-sm">
          Notizen
          <UTextarea
            :model-value="form.notes"
            maxlength="4000"
            :required="form.outcome !== 'completed'"
            class="w-full"
            @update:model-value="form.notes = String($event ?? '')"
          />
        </label>
        <label v-if="item.submission" class="grid gap-1 text-sm">
          Korrekturgrund
          <UTextarea
            :model-value="form.correction_reason"
            maxlength="1000"
            minlength="5"
            required
            class="w-full"
            @update:model-value="form.correction_reason = String($event ?? '')"
          />
        </label>
        <UAlert
          v-if="invalid"
          color="error"
          variant="subtle"
          role="alert"
          description="Bitte Zeiten prüfen (höchstens 24 Stunden). Abweichungen und Korrekturen erfordern mindestens fünf Zeichen Begründung."
        />
        <div class="flex flex-wrap gap-2">
          <UButton type="submit" color="primary" variant="solid">Entwurf speichern</UButton>
          <UButton
            v-if="item.status === 'draft' && item.draft && 'outcome' in item.draft"
            type="button"
            :disabled="dirty"
            color="neutral"
            variant="outline"
            @click="pending = { kind: 'submit' }"
          >
            Nachweis einreichen
          </UButton>
        </div>
      </form>
      <label v-if="item.can_review" class="grid gap-1 text-sm">
        Prüfvermerk
        <UTextarea
          maxlength="2000"
          :model-value="note"
          class="w-full"
          @update:model-value="note = String($event ?? '')"
        />
      </label>
      <div class="flex flex-wrap gap-2">
        <template v-if="item.can_review">
          <UButton
            v-if="item.status === 'submitted'"
            type="button"
            color="primary"
            variant="solid"
            @click="pending = { kind: 'confirm', note }"
          >
            Nachweis bestätigen
          </UButton>
          <UButton
            v-for="key in ['request_correction', 'dispute'] as const"
            :key="key"
            type="button"
            color="neutral"
            variant="outline"
            :disabled="note.trim().length < 5"
            @click="pending = { kind: key, note }"
          >
            {{ labels[key] }}
          </UButton>
        </template>
        <UButton
          v-if="item.can_customer_confirm && !item.customer_confirmed"
          type="button"
          color="primary"
          variant="solid"
          @click="pending = { kind: 'customer_confirm' }"
        >
          Als Firma bestätigen
        </UButton>
      </div>
    </template>
  </fieldset>
</template>
