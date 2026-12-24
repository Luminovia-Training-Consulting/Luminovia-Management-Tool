<script setup lang="ts">
import { ref, watch } from 'vue'
import { useCourseQuery } from '~/composables/useCourseQuery'
import { accents, readColors, saveColors, type Palette } from '~/lib/agenda-display'
import { calendarSwatches } from '../../../shared/calendar/schema'
import Select from '~/components/ui/Select.vue'
import Button from '~/components/ui/Button.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import CourseFeedback from '~/components/molecules/CourseFeedback.vue'
const emit = defineEmits<{ saved: [palette: Palette] }>()
const { value, status, busy, notice, warning, reload, save } = useCourseQuery(() => 'palette', readColors, {
  cacheKey: 'agenda:colors',
})
const labels = {
  personal_event_color: 'Private Termine',
  assignment_event_color: 'Aufträge und Kurse',
  customer_event_color: 'Kundentermine',
}
const draft = ref<Palette>()
watch(value, (item) => (draft.value = item && { ...item }))
async function submit() {
  const data = draft.value
  if (!data) return
  await save(async (ctx) => {
    const result = await saveColors(ctx, data)
    if (!ctx.signal.aborted) emit('saved', result)
  }, 'Kalenderfarben gespeichert.')
}
</script>
<template>
  <CourseFeedback :notice="notice" :warning="warning" @reload="reload" />
  <AsyncState v-if="!draft" :state="status" @retry="reload" />
  <form v-else @submit.prevent="submit">
    <fieldset :disabled="busy || !!warning" class="grid min-w-0 gap-4 text-sm">
      <label
        v-for="(name, key) in labels"
        :key="key"
        class="grid gap-1 border-l-4 pl-3"
        :class="accents[calendarSwatches[draft[key]]][1]"
        >{{ name
        }}<Select v-model="draft[key]"
          ><option v-for="(token, hex) in calendarSwatches" :key="hex" :value="hex">
            {{ accents[token][0] }}
          </option></Select
        ></label
      >
      <Button type="submit">Farben speichern</Button>
    </fieldset>
  </form>
</template>
