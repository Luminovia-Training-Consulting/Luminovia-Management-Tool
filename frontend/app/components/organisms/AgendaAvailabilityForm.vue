<script setup lang="ts">
import { computed } from 'vue'
import FieldLabel from '~/components/atoms/FieldLabel.vue'
import type { AvailabilityKind } from '~/lib/availability'
import { selectItem, type PortalSelectItem } from '~/lib/select-items'
import { portalCardClass } from '~/lib/tones'

export interface AvailabilityFormValues {
  kind: AvailabilityKind
  starts_at: string
  ends_at: string
  time_zone: string
  notes: string
  share_with_management: boolean
}

const props = defineProps<{
  form: AvailabilityFormValues
  zoneItems: PortalSelectItem[]
  isEditing: boolean
  busy: boolean
}>()

const emit = defineEmits<{
  submit: []
  cancel: []
  'update:kind': [value: AvailabilityKind]
  'update:time-zone': [value: string]
  'update:starts-at': [value: string]
  'update:ends-at': [value: string]
  'update:notes': [value: string]
  'update:share-with-management': [value: boolean]
}>()

const kindItems = [selectItem('Verfügbar', 'available'), selectItem('Blockiert', 'unavailable')]

const kindModel = computed<string>({
  get: () => props.form.kind,
  set: (value) => emit('update:kind', value === 'unavailable' ? 'unavailable' : 'available'),
})
const timeZoneModel = computed<string>({
  get: () => props.form.time_zone,
  set: (value) => emit('update:time-zone', value),
})
const startsAtModel = computed<string>({
  get: () => props.form.starts_at,
  set: (value) => emit('update:starts-at', value),
})
const endsAtModel = computed<string>({
  get: () => props.form.ends_at,
  set: (value) => emit('update:ends-at', value),
})
const notesModel = computed<string>({
  get: () => props.form.notes,
  set: (value) => emit('update:notes', value),
})
</script>

<template>
  <UCard :class="portalCardClass()" :ui="{ body: 'p-4' }">
    <form class="grid gap-3" @submit.prevent="emit('submit')">
      <div class="flex items-center justify-between gap-2">
        <h3 class="font-semibold">
          {{ isEditing ? 'Verfügbarkeit bearbeiten' : 'Neue Verfügbarkeit eintragen' }}
        </h3>
        <UButton
          v-if="isEditing"
          type="button"
          color="neutral"
          variant="ghost"
          size="sm"
          class="rounded-full"
          @click="emit('cancel')"
        >
          Abbrechen
        </UButton>
      </div>

      <fieldset :disabled="busy" class="grid min-w-0 gap-3">
        <div class="grid gap-3 sm:grid-cols-2">
          <FieldLabel label="Art">
            <USelect
              v-model="kindModel"
              :items="kindItems"
              value-key="value"
              label-key="label"
              class="w-full"
            />
          </FieldLabel>

          <FieldLabel label="Zeitzone">
            <USelect
              v-model="timeZoneModel"
              :items="zoneItems"
              value-key="value"
              label-key="label"
              class="w-full"
            />
          </FieldLabel>
        </div>

        <div class="grid gap-3 sm:grid-cols-2">
          <FieldLabel label="Beginn">
            <UInput v-model="startsAtModel" type="datetime-local" required class="w-full" />
          </FieldLabel>

          <FieldLabel label="Ende">
            <UInput v-model="endsAtModel" type="datetime-local" required class="w-full" />
          </FieldLabel>
        </div>

        <FieldLabel
          label="Notiz (privat)"
          :hint="`${[...form.notes].length} / 2.000 Zeichen · Nur für dich sichtbar`"
        >
          <UTextarea
            v-model="notesModel"
            maxlength="2000"
            :rows="3"
            placeholder="Optionale Notiz"
            class="w-full"
          />
        </FieldLabel>

        <UCheckbox
          :model-value="form.share_with_management"
          label="Für Management & Disposition freigeben"
          @update:model-value="emit('update:share-with-management', $event === true)"
        />

        <div class="flex flex-wrap gap-2">
          <UButton type="submit" color="primary" variant="solid" class="rounded-full">
            {{ isEditing ? 'Änderungen speichern' : 'Verfügbarkeit speichern' }}
          </UButton>
          <UButton
            v-if="isEditing"
            type="button"
            color="neutral"
            variant="outline"
            class="rounded-full"
            @click="emit('cancel')"
          >
            Bearbeitung verwerfen
          </UButton>
        </div>
      </fieldset>
    </form>
  </UCard>
</template>
