<script setup lang="ts">
import Disclosure from '~/components/ui/Disclosure.vue'
import { computed, ref, watch } from 'vue'
import { courseGradePolicySchema, type GradeBook, type GradeChange } from '~/lib/course-gradebook'
import Select from '~/components/ui/Select.vue'
import Input from '~/components/ui/Input.vue'
import Button from '~/components/ui/Button.vue'
const props = defineProps<{ book: GradeBook }>()
defineEmits<{ change: [action: GradeChange] }>()
const defaultBands = () => [
  { minimum: '50', label: 'Bestanden' },
  { minimum: '0', label: 'Nicht bestanden' },
]
const scheme = ref(props.book.policy?.scheme ?? 'percentage')
const bands = ref(
  props.book.policy?.bands.length
    ? props.book.policy.bands.map((b) => ({ ...b, minimum: String(b.minimum) }))
    : defaultBands(),
)
const preview = ref(false)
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
  <Disclosure class="min-w-0" content-class="grid gap-3" label="Bewertungsschlüssel ändern">
    <fieldset class="mt-2 grid min-w-0 gap-3" :disabled="preview">
      <label
        >Bewertung<Select v-model="scheme"
          ><option value="percentage">Prozent</option>
          <option value="bands">Notenstufen</option></Select
        ></label
      >
      <template v-if="scheme === 'bands'">
        <div v-for="(row, i) in bands" :key="i" class="grid min-w-0 gap-2 sm:grid-cols-2">
          <label>Ab Prozent<Input v-model="row.minimum" type="number" min="0" max="100" /></label
          ><label>Bezeichnung<Input v-model="row.label" maxlength="80" /></label>
          <Button v-if="bands.length > 2" variant="ghost" @click="bands.splice(i, 1)">Stufe entfernen</Button>
        </div>
        <Button variant="outline" v-if="bands.length < 10" @click="bands.push({ minimum: '', label: '' })"
          >Stufe ergänzen</Button
        >
        <p v-if="!policy" class="text-danger">
          Eindeutige Bezeichnungen und Prozentgrenzen von 0 bis 100 angeben. Eine Stufe muss bei 0 beginnen.
        </p>
      </template>
    </fieldset>
    <Button v-if="!preview" variant="outline" :disabled="!policy" @click="preview = true"
      >Schlüssel prüfen</Button
    >
    <div v-else-if="policy" class="grid gap-2">
      <p>Neue Version {{ (book.policy?.version ?? 0) + 1 }} für künftige Veröffentlichungen übernehmen?</p>
      <Button @click="$emit('change', { kind: 'policy', policy })">Schlüssel veröffentlichen</Button
      ><Button variant="outline" @click="preview = false">Zurück</Button>
    </div>
  </Disclosure>
</template>
