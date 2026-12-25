<script setup lang="ts">
import type { VenueDraft } from '~/lib/course-delivery'
defineProps<{ busy: boolean; editing?: boolean }>()
defineEmits<{ save: []; cancel: [] }>()
const draft = defineModel<VenueDraft>({ required: true })
const fields = {
  name: 'Bezeichnung',
  street: 'Straße',
  house_number: 'Hausnummer',
  postal_code: 'Postleitzahl',
  city: 'Ort',
  country: 'Land',
  room: 'Raum',
  time_zone: 'Zeitzone',
}
</script>
<template>
  <form class="grid gap-3" @submit.prevent="$emit('save')">
    <h3 class="font-medium">{{ editing ? 'Veranstaltungsort bearbeiten' : 'Neuer Veranstaltungsort' }}</h3>
    <p class="text-xs text-muted">
      Der Ort wird im Firmenverzeichnis gespeichert. Du kannst ihn danach als Kursstandard oder für einzelne
      Termine auswählen.
    </p>
    <fieldset class="grid gap-2" :disabled="busy">
      <label v-for="(label, key) in fields" :key="key" class="grid gap-1">
        {{ label }}
        <UInput
          :model-value="draft[key]"
          :required="['name', 'city', 'country', 'time_zone'].includes(key)"
          :maxlength="key === 'country' ? 100 : key === 'city' || key === 'name' ? 160 : 1000"
          class="w-full"
          @update:model-value="draft = { ...draft, [key]: String($event ?? '') }"
        />
      </label>
    </fieldset>
    <UButton type="submit" :disabled="busy">Ort speichern</UButton>
    <UButton type="button" color="neutral" variant="ghost" :disabled="busy" @click="$emit('cancel')"
      >Abbrechen</UButton
    >
  </form>
</template>
