<script setup lang="ts">
import { computed, ref, toRaw, watch } from 'vue'
import PortalDisclosure from '~/components/atoms/PortalDisclosure.vue'
import { courseGradePolicySchema, type GradeBook, type GradeChange } from '~/lib/course-gradebook'
import { selectItem } from '~/lib/select-items'
const props = defineProps<{ book: GradeBook }>()
defineEmits<{ change: [action: GradeChange] }>()
const rowKeys = new WeakMap<object, number>()
let nextRowKey = 1
function rowKey(item: object): number {
  const raw = toRaw(item)
  let key = rowKeys.get(raw)
  if (key === undefined) {
    key = nextRowKey++
    rowKeys.set(raw, key)
  }
  return key
}
const defaultBands = () => [
  { minimum: '50', label: 'Bestanden' },
  { minimum: '0', label: 'Nicht bestanden' },
]
const schemeItems = [selectItem('Prozent', 'percentage'), selectItem('Notenstufen', 'bands')]
const scheme = ref<'percentage' | 'bands'>(props.book.policy?.scheme ?? 'percentage')
const bands = ref(
  props.book.policy?.bands.length
    ? props.book.policy.bands.map((b) => ({ ...b, minimum: String(b.minimum) }))
    : defaultBands(),
)
const preview = ref(false)
function updateScheme(value: unknown) {
  if (value === 'percentage' || value === 'bands') scheme.value = value
}
watch(
  () => props.book.policy,
  (next) => {
    scheme.value = next?.scheme ?? 'percentage'
    bands.value = next?.bands.length
      ? next.bands.map((b) => ({ ...b, minimum: String(b.minimum) }))
      : defaultBands()
    preview.value = false
  },
)
const policy = computed(
  () =>
    courseGradePolicySchema.safeParse({
      scheme: scheme.value,
      bands:
        scheme.value === 'percentage'
          ? []
          : bands.value.map((band) => ({
              ...band,
              minimum: band.minimum === '' ? null : Number(band.minimum),
            })),
    }).data,
)
</script>
<template>
  <PortalDisclosure class="min-w-0" content-class="grid gap-3" label="Bewertungsschlüssel ändern">
    <fieldset class="mt-2 grid min-w-0 gap-3" :disabled="preview">
      <label class="grid gap-1"
        >Bewertung<USelect
          :model-value="scheme"
          :items="schemeItems"
          class="w-full"
          @update:model-value="updateScheme"
      /></label>
      <template v-if="scheme === 'bands'">
        <div v-for="(row, i) in bands" :key="rowKey(row)" class="grid min-w-0 gap-2 sm:grid-cols-2">
          <label class="grid gap-1"
            >Ab Prozent<UInput
              :model-value="row.minimum"
              type="number"
              :min="0"
              :max="100"
              class="w-full"
              @update:model-value="row.minimum = String($event ?? '')"
          /></label>
          <label class="grid gap-1"
            >Bezeichnung<UInput v-model="row.label" :maxlength="80" class="w-full"
          /></label>
          <UButton v-if="bands.length > 2" color="neutral" variant="ghost" @click="bands.splice(i, 1)"
            >Stufe entfernen</UButton
          >
        </div>
        <UButton
          v-if="bands.length < 10"
          color="neutral"
          variant="outline"
          @click="bands.push({ minimum: '', label: '' })"
          >Stufe ergänzen</UButton
        >
        <p v-if="!policy" class="text-danger">
          Eindeutige Bezeichnungen und Prozentgrenzen von 0 bis 100 angeben. Eine Stufe muss bei 0 beginnen.
        </p>
      </template>
    </fieldset>
    <UButton v-if="!preview" color="neutral" variant="outline" :disabled="!policy" @click="preview = true"
      >Schlüssel prüfen</UButton
    >
    <div v-else-if="policy" class="grid gap-2">
      <p>Neue Version {{ (book.policy?.version ?? 0) + 1 }} für künftige Veröffentlichungen übernehmen?</p>
      <UButton color="primary" variant="solid" @click="$emit('change', { kind: 'policy', policy })"
        >Schlüssel veröffentlichen</UButton
      ><UButton color="neutral" variant="outline" @click="preview = false">Zurück</UButton>
    </div>
  </PortalDisclosure>
</template>
