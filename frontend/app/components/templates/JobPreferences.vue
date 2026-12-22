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
import Alert from '~/components/ui/Alert.vue'
import Button from '~/components/ui/Button.vue'
import Card from '~/components/ui/Card.vue'
import Disclosure from '~/components/ui/Disclosure.vue'
import Input from '~/components/ui/Input.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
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
  <Card accent="peach" class="rounded-2xl p-4">
    <Disclosure :open="open" label="Unterrichtspräferenzen" content-class="space-y-3" @toggle="toggle">
      <AsyncState v-if="!draft" :state="state" @retry="retry++" />
      <form v-else @submit.prevent="submit">
        <fieldset :disabled="busy" class="grid min-w-0 gap-4">
          <p class="text-sm text-muted-foreground">Diese Angaben verbessern deine Auftragsvorschläge.</p>
          <div class="flex flex-wrap gap-2">
            <Button
              v-for="format in teachingFormats"
              :key="format"
              shape="pill"
              :variant="draft.delivery_formats.includes(format) ? 'default' : 'outline'"
              :aria-pressed="draft.delivery_formats.includes(format)"
              @click="draft.delivery_formats = toggleOption(draft.delivery_formats, format)"
              >{{ formatLabel[format] }}</Button
            >
          </div>
          <label class="grid gap-1 text-sm"
            >Sprachkürzel<Input v-model="languages" maxlength="60" placeholder="de, en"
          /></label>
          <div class="flex flex-wrap gap-2">
            <Button
              v-for="(label, i) in weekdays"
              :key="label"
              size="sm"
              shape="pill"
              :variant="draft.teaching_days.includes(i + 1) ? 'default' : 'outline'"
              :aria-pressed="draft.teaching_days.includes(i + 1)"
              @click="draft.teaching_days = toggleOption(draft.teaching_days, i + 1)"
              >{{ label }}</Button
            >
          </div>
          <div class="grid gap-3 sm:grid-cols-2">
            <label class="grid gap-1 text-sm"
              >Unterricht ab<Input v-model="start" type="time" :required="!!end"
            /></label>
            <label class="grid gap-1 text-sm"
              >Unterricht bis<Input v-model="end" type="time" :required="!!start"
            /></label>
          </div>
          <Alert v-if="start && end && start >= end" tone="warning" role="alert">
            Das Ende muss nach dem Beginn liegen.
          </Alert>
          <Button
            variant="outline"
            shape="pill"
            :aria-pressed="draft.urgent_cover"
            @click="draft.urgent_cover = !draft.urgent_cover"
            >{{
              draft.urgent_cover ? 'Kurzfristige Vertretung möglich' : 'Keine kurzfristige Vertretung'
            }}</Button
          >
          <Button type="submit" shape="pill" :disabled="!!start && !!end && start >= end">
            Präferenzen speichern
          </Button>
          <Alert v-if="error" tone="destructive">{{ error }}</Alert>
          <Alert v-if="saved" tone="success">Präferenzen gespeichert.</Alert>
        </fieldset>
      </form>
    </Disclosure>
  </Card>
</template>
