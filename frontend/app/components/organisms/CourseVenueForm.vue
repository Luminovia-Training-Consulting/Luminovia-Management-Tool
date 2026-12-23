<script setup lang="ts">
import Input from '~/components/ui/Input.vue'
import Button from '~/components/ui/Button.vue'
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
    <p class="text-xs text-muted-foreground">
      Der Ort wird im Firmenverzeichnis gespeichert. Du kannst ihn danach als Kursstandard oder für einzelne
      Termine auswählen.
    </p>
    <fieldset class="grid gap-2" :disabled="busy">
      <label v-for="(label, key) in fields" :key="key" class="grid gap-1"
        >{{ label }}
        <Input
          :model-value="draft[key]"
          :required="['name', 'city', 'country', 'time_zone'].includes(key)"
          :maxlength="key === 'country' ? 100 : key === 'city' || key === 'name' ? 160 : 1000"
          @update:model-value="draft = { ...draft, [key]: $event ?? '' }"
        />
      </label>
    </fieldset>
    <Button type="submit" :disabled="busy">Ort speichern</Button>
    <Button variant="ghost" :disabled="busy" @click="$emit('cancel')">Abbrechen</Button>
  </form>
</template>
