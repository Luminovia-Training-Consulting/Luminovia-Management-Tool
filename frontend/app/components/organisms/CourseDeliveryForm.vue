<script setup lang="ts">
import { computed, ref } from 'vue'
import CourseDeliveryFields from '~/components/molecules/CourseDeliveryFields.vue'
import { courseTime } from '~/lib/course-library'
import { fromSelectValue, selectItem, toSelectValue } from '~/lib/select-items'
import {
  type CourseVenue,
  type DeliveryView,
  type DeliveryDraft,
  type DeliveryConfig,
} from '~/lib/course-delivery'
const props = defineProps<{
  view: DeliveryView
  venues: CourseVenue[]
  zone: string | null
  busy: boolean
  locked: boolean
}>()
const draft = defineModel<DeliveryDraft>({ required: true })
defineEmits<{ save: []; cancel: []; venue: [] }>()
const selected = ref(props.view.sessions[0]?.id ?? '')
const sessionItems = computed(() =>
  props.view.sessions.map((row, index) =>
    selectItem(`${index + 1} · ${courseTime(row.starts_at, props.zone)}`, row.id),
  ),
)
const active = computed(() => props.view.sessions.find((row) => row.id === selected.value))
const companyPlatform = computed(() =>
  props.view.sessions.some((slot) => slot.effective?.meeting_platform === 'company'),
)
const override = computed(() =>
  Object.hasOwn(draft.value.overrides, selected.value)
    ? draft.value.overrides[selected.value]
    : active.value?.override,
)
function change(value: DeliveryConfig | null) {
  if (!active.value) return
  draft.value = { ...draft.value, overrides: { ...draft.value.overrides, [active.value.id]: value } }
}
</script>
<template>
  <form class="grid min-w-0 gap-4" @submit.prevent="$emit('save')">
    <fieldset :disabled="busy || locked" class="grid min-w-0 gap-4">
      <legend class="mb-2 font-semibold">Kursstandard</legend>
      <CourseDeliveryFields
        :value="draft.defaults"
        :venues="venues"
        :company-platform="companyPlatform"
        @change="draft = { ...draft, defaults: $event }"
      />
      <UButton
        v-if="view.organisation_id"
        type="button"
        color="neutral"
        variant="outline"
        @click="$emit('venue')"
        >Veranstaltungsort anlegen</UButton
      >
      <template v-if="view.sessions.length">
        <UButton
          type="button"
          color="neutral"
          variant="outline"
          class="whitespace-normal"
          :aria-pressed="draft.overrides_enabled"
          @click="draft = { ...draft, overrides_enabled: !draft.overrides_enabled }"
          >{{ draft.overrides_enabled ? 'Einzeltermine angepasst' : 'Einzeltermine anpassen' }}</UButton
        >
        <div v-if="draft.overrides_enabled" class="grid min-w-0 gap-3 border-t border-hairline pt-4">
          <label class="grid min-w-0 gap-1"
            >Termin auswählen
            <USelect
              :model-value="toSelectValue(selected)"
              :items="sessionItems"
              class="w-full"
              @update:model-value="selected = fromSelectValue($event)"
            />
          </label>
          <p class="text-xs text-muted">
            Leere Felder übernehmen den Kursstandard. Die Änderungen gelten nur für diesen Termin.
          </p>
          <CourseDeliveryFields
            :key="selected"
            :value="override ?? {}"
            :venues="venues"
            :inherit="draft.defaults"
            :company-platform="companyPlatform"
            @change="change"
          />
          <UButton
            v-if="override"
            type="button"
            color="neutral"
            variant="ghost"
            class="whitespace-normal"
            @click="change(null)"
            >Termin auf Kursstandard setzen</UButton
          >
        </div>
      </template>
    </fieldset>
    <div class="grid gap-2">
      <UButton type="submit" color="primary" variant="solid" :disabled="busy || locked">{{
        busy ? 'Wird gespeichert …' : 'Durchführung speichern'
      }}</UButton>
      <UButton type="button" color="neutral" variant="ghost" :disabled="busy" @click="$emit('cancel')"
        >Abbrechen</UButton
      >
    </div>
  </form>
</template>
