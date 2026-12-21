<script setup lang="ts">
import { computed, ref } from 'vue'
import CourseDeliveryFields from '~/components/molecules/CourseDeliveryFields.vue'
import Button from '~/components/ui/Button.vue'
import Select from '~/components/ui/Select.vue'
import { courseTime } from '~/lib/course-library'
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
      <Button v-if="view.organisation_id" variant="outline" @click="$emit('venue')"
        >Veranstaltungsort anlegen</Button
      >
      <template v-if="view.sessions.length">
        <Button
          variant="outline"
          class="whitespace-normal"
          :aria-pressed="draft.overrides_enabled"
          @click="draft = { ...draft, overrides_enabled: !draft.overrides_enabled }"
          >{{ draft.overrides_enabled ? 'Einzeltermine angepasst' : 'Einzeltermine anpassen' }}</Button
        >
        <div v-if="draft.overrides_enabled" class="grid min-w-0 gap-3 border-t border-hairline pt-4">
          <label class="grid min-w-0 gap-1"
            >Termin auswählen
            <Select v-model="selected">
              <option v-for="(row, index) in view.sessions" :key="row.id" :value="row.id">
                {{ index + 1 }} · {{ courseTime(row.starts_at, zone) }}
              </option>
            </Select>
          </label>
          <p class="text-xs text-muted-foreground">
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
          <Button v-if="override" variant="ghost" class="whitespace-normal" @click="change(null)"
            >Termin auf Kursstandard setzen</Button
          >
        </div>
      </template>
    </fieldset>
    <div class="grid gap-2">
      <Button type="submit" :disabled="busy || locked">{{
        busy ? 'Wird gespeichert …' : 'Durchführung speichern'
      }}</Button>
      <Button variant="ghost" :disabled="busy" @click="$emit('cancel')">Abbrechen</Button>
    </div>
  </form>
</template>
