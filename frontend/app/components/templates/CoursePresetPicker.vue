<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import { readPresets, adopt, type Adoption, type Selection } from '~/lib/course-presets'
import { modes } from '~/lib/course-delivery'
import { useCourseQuery } from '~/composables/useCourseQuery'
import Button from '~/components/ui/Button.vue'
import Checkbox from '~/components/ui/Checkbox.vue'
import Select from '~/components/ui/Select.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
const props = defineProps<{ company: string; applied?: Selection | null; series?: boolean }>()
const emit = defineEmits<{ apply: [value: Adoption]; clear: [] }>()
const expanded = ref(false)
const { value, status, reload } = useCourseQuery(
  () => (expanded.value || props.applied ? props.company : ''),
  (ctx) => readPresets(ctx, props.company),
  { cacheKey: 'course:presets-picker' },
)
const id = ref('')
const row = computed(() => value.value?.find((r) => r.id === id.value))
const applied = computed(() =>
  value.value?.find((r) => r.id === props.applied?.id && r.revision === props.applied?.revision),
)
const zone = ref(false),
  delivery = ref(false),
  times = ref(false)
watch(row, () => (zone.value = delivery.value = times.value = false))
function apply() {
  if (!row.value) return
  emit('apply', adopt(props.company, row.value, zone.value, delivery.value, times.value))
  expanded.value = false
}
</script>
<template>
  <div class="grid gap-2 rounded-lg border p-3 text-sm">
    <Button variant="outline" @click="expanded = !expanded" :aria-expanded="expanded">Firmenvorgaben</Button>
    <template v-if="applied"
      ><p>Übernommen · {{ applied.name }} · Version {{ applied.revision }}</p></template
    >
    <p v-else-if="applied === undefined && props.applied && value" role="alert">
      Die gewählte Vorgabe ist veraltet. Bitte erneut auswählen.
    </p>
    <Button v-if="props.applied" variant="ghost" @click="emit('clear')">Verknüpfung lösen</Button>
    <AsyncState v-if="!value && (expanded || props.applied)" :state="status" @retry="reload" />
    <template v-else-if="expanded && value">
      <p v-if="!value.length">Keine aktiven Vorgaben für diese Firma.</p>
      <Select v-else v-model="id" aria-label="Firmenvorgabe"
        ><option value="">Vorgabe wählen</option>
        <option v-for="preset in value" :key="preset.id" :value="preset.id">{{ preset.name }}</option></Select
      >
      <template v-if="row">
        <p v-if="row.config.contact_id">Der hinterlegte Kontakt wird zugeordnet.</p>
        <Checkbox v-if="!series && row.config.time_zone" v-model="zone"
          >Zeitzone ändern auf {{ row.config.time_zone }} (Ortszeiten bleiben gleich)</Checkbox
        >
        <Checkbox v-if="row.config.delivery" v-model="delivery"
          >Format übernehmen · {{ modes[row.config.delivery.mode] }}</Checkbox
        >
        <Checkbox v-if="row.config.starts_at && row.config.ends_at" v-model="times"
          >Uhrzeiten bestehender Termine ersetzen · {{ row.config.starts_at }} –
          {{ row.config.ends_at }}</Checkbox
        >
        <Button variant="secondary" @click="apply">Vorgaben übernehmen</Button>
      </template></template
    >
  </div>
</template>
