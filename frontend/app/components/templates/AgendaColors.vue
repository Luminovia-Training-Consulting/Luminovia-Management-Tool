<script setup lang="ts">
import { ref, watch } from 'vue'
import { useCourseQuery } from '~/composables/useCourseQuery'
import { accents, readColors, saveColors, type Palette } from '~/lib/agenda-display'
import { calendarSwatches } from '../../../shared/calendar/schema'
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
type SwatchHex = keyof typeof calendarSwatches
const swatchItems: Array<{ label: string; value: SwatchHex }> = (
  Object.keys(calendarSwatches) as SwatchHex[]
).map((hex) => ({
  label: accents[calendarSwatches[hex]][0],
  value: hex,
}))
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
        }}<USelect
          v-model="draft[key]"
          :items="swatchItems"
          value-key="value"
          label-key="label"
          class="w-full"
      /></label>
      <UButton type="submit" color="primary" variant="solid" class="rounded-full">Farben speichern</UButton>
    </fieldset>
  </form>
</template>
