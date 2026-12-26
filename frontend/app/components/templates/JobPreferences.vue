<script setup lang="ts">
import { ref, watch } from 'vue'
import { useScopedAction } from '~/composables/useScopedAction'
import {
  lecturerPreferences,
  updatePreferences,
  formatLabel,
  weekdays,
  teachingFormats,
  toggleOption,
  type LecturerPreferences,
} from '~/lib/job-matching'
import PortalDisclosure from '~/components/atoms/PortalDisclosure.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import { portalCardClass } from '~/lib/tones'
const open = ref(false)
const { run, state, retry, data, error, busy } = useScopedAction(
  () => (open.value ? 'preferences' : undefined),
  lecturerPreferences,
)
const draft = ref<LecturerPreferences>()
const languages = ref(''),
  start = ref(''),
  end = ref(''),
  saved = ref(false)
watch(
  data,
  (current) => {
    draft.value = current ? { ...current } : undefined
    languages.value = current?.teaching_languages.join(', ') ?? ''
    start.value = current?.teaching_start?.slice(0, 5) ?? ''
    end.value = current?.teaching_end?.slice(0, 5) ?? ''
    saved.value = false
  },
  { flush: 'sync' },
)
function submit() {
  if (!draft.value) return
  saved.value = false
  const values = { ...draft.value, teaching_start: start.value || null, teaching_end: end.value || null }
  void run(
    (rpc, current) => updatePreferences(rpc, current, values, languages.value),
    (result) => {
      data.value = result
      saved.value = true
    },
  )
}
function toggle(value: boolean) {
  open.value = value
}
</script>
<template>
  <UCard :class="portalCardClass({ accent: 'peach' })" :ui="{ body: 'p-4' }">
    <PortalDisclosure :open="open" label="Unterrichtspräferenzen" content-class="space-y-3" @toggle="toggle">
      <AsyncState v-if="!draft" :state="state" @retry="retry++" />
      <form v-else @submit.prevent="submit">
        <fieldset :disabled="busy" class="grid min-w-0 gap-4">
          <p class="text-sm text-muted">Diese Angaben verbessern deine Auftragsvorschläge.</p>
          <div class="flex flex-wrap gap-2">
            <UButton
              v-for="format in teachingFormats"
              :key="format"
              type="button"
              class="rounded-full"
              :color="draft.delivery_formats.includes(format) ? 'primary' : 'neutral'"
              :variant="draft.delivery_formats.includes(format) ? 'solid' : 'outline'"
              :aria-pressed="draft.delivery_formats.includes(format)"
              @click="draft.delivery_formats = toggleOption(draft.delivery_formats, format)"
              >{{ formatLabel[format] }}</UButton
            >
          </div>
          <label class="grid gap-1 text-sm"
            >Sprachkürzel<UInput v-model="languages" class="w-full" :maxlength="60" placeholder="de, en"
          /></label>
          <div class="flex flex-wrap gap-2">
            <UButton
              v-for="(label, i) in weekdays"
              :key="label"
              type="button"
              size="sm"
              class="rounded-full"
              :color="draft.teaching_days.includes(i + 1) ? 'primary' : 'neutral'"
              :variant="draft.teaching_days.includes(i + 1) ? 'solid' : 'outline'"
              :aria-pressed="draft.teaching_days.includes(i + 1)"
              @click="draft.teaching_days = toggleOption(draft.teaching_days, i + 1)"
              >{{ label }}</UButton
            >
          </div>
          <div class="grid gap-3 sm:grid-cols-2">
            <label class="grid gap-1 text-sm"
              >Unterricht ab<UInput v-model="start" type="time" class="w-full" :required="!!end"
            /></label>
            <label class="grid gap-1 text-sm"
              >Unterricht bis<UInput v-model="end" type="time" class="w-full" :required="!!start"
            /></label>
          </div>
          <UAlert
            v-if="start && end && start >= end"
            color="warning"
            variant="subtle"
            role="alert"
            title="Das Ende muss nach dem Beginn liegen."
          />
          <UButton
            type="button"
            color="neutral"
            variant="outline"
            class="rounded-full"
            :aria-pressed="draft.urgent_cover"
            @click="draft.urgent_cover = !draft.urgent_cover"
            >{{
              draft.urgent_cover ? 'Kurzfristige Vertretung möglich' : 'Keine kurzfristige Vertretung'
            }}</UButton
          >
          <UButton type="submit" class="rounded-full" :disabled="!!start && !!end && start >= end">
            Präferenzen speichern
          </UButton>
          <UAlert v-if="error" color="error" variant="subtle" role="alert" :title="error" />
          <UAlert
            v-if="saved"
            color="success"
            variant="subtle"
            role="status"
            title="Präferenzen gespeichert."
          />
        </fieldset>
      </form>
    </PortalDisclosure>
  </UCard>
</template>
