<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import { readPresets, adopt, type Adoption, type Selection } from '~/lib/course-presets'
import { modes } from '~/lib/course-delivery'
import { useCourseQuery } from '~/composables/useCourseQuery'
import { fromSelectValue, selectItem, toSelectValue, type PortalSelectItem } from '~/lib/select-items'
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
const presetItems = computed<PortalSelectItem[]>(() => [
  selectItem('Vorgabe wählen', ''),
  ...(value.value ?? []).map((preset) => selectItem(preset.name, preset.id)),
])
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
    <UButton
      type="button"
      color="neutral"
      variant="outline"
      :aria-expanded="expanded"
      @click="expanded = !expanded"
      >Firmenvorgaben</UButton
    >
    <template v-if="applied"
      ><p>Übernommen · {{ applied.name }} · Version {{ applied.revision }}</p></template
    >
    <p v-else-if="applied === undefined && props.applied && value" role="alert">
      Die gewählte Vorgabe ist veraltet. Bitte erneut auswählen.
    </p>
    <UButton v-if="props.applied" type="button" color="neutral" variant="ghost" @click="emit('clear')"
      >Verknüpfung lösen</UButton
    >
    <AsyncState v-if="!value && (expanded || props.applied)" :state="status" @retry="reload" />
    <template v-else-if="expanded && value">
      <p v-if="!value.length">Keine aktiven Vorgaben für diese Firma.</p>
      <USelect
        v-else
        :model-value="toSelectValue(id)"
        :items="presetItems"
        value-key="value"
        label-key="label"
        aria-label="Firmenvorgabe"
        class="w-full"
        @update:model-value="id = fromSelectValue($event)"
      />
      <template v-if="row">
        <p v-if="row.config.contact_id">Der hinterlegte Kontakt wird zugeordnet.</p>
        <UCheckbox
          v-if="!series && row.config.time_zone"
          :model-value="zone"
          :label="`Zeitzone ändern auf ${row.config.time_zone} (Ortszeiten bleiben gleich)`"
          @update:model-value="zone = $event === true"
        />
        <UCheckbox
          v-if="row.config.delivery"
          :model-value="delivery"
          :label="`Format übernehmen · ${modes[row.config.delivery.mode]}`"
          @update:model-value="delivery = $event === true"
        />
        <UCheckbox
          v-if="row.config.starts_at && row.config.ends_at"
          :model-value="times"
          :label="`Uhrzeiten bestehender Termine ersetzen · ${row.config.starts_at} – ${row.config.ends_at}`"
          @update:model-value="times = $event === true"
        />
        <UButton type="button" color="neutral" variant="soft" @click="apply">Vorgaben übernehmen</UButton>
      </template></template
    >
  </div>
</template>
