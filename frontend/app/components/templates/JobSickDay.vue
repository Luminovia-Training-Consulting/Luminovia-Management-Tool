<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import { useScopedAction } from '~/composables/useScopedAction'
import { readAllocation, type Allocation } from '~/lib/orders'
import { reportIllness, teachingDays } from '~/lib/job-sick-day'
import { fromSelectValue, selectItem, toSelectValue, type PortalSelectItem } from '~/lib/select-items'
import PortalDisclosure from '~/components/atoms/PortalDisclosure.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
const props = defineProps<{ assignment: Allocation; zone: string }>()
const emit = defineEmits<{ released: [] }>()
const open = ref(false),
  day = ref('')
const { data, error, run, state, retry, busy } = useScopedAction(
  () => (open.value ? props.assignment.id : undefined),
  async (_, ctx) => {
    const current = await readAllocation(ctx.client, ctx.session, props.assignment.job_id, ctx.signal)
    if (current.id !== props.assignment.id) throw new Error('conflict')
    return { assignment: current, days: teachingDays(current, props.zone) }
  },
)
const dayItems = computed<PortalSelectItem[]>(() => [
  selectItem('Bitte auswählen', ''),
  ...(data.value?.days.map((item) => selectItem(item.label, item.date)) ?? []),
])
watch(data, () => {
  day.value = ''
})
function toggle(value: boolean) {
  open.value = value
}
function confirm() {
  void run(
    (rpc, source, key) => reportIllness(rpc, source.assignment, props.zone, day.value, key),
    () => emit('released'),
  )
}
</script>
<template>
  <PortalDisclosure
    :open="open"
    label="Für einen Unterrichtstag krankmelden"
    class="rounded-lg text-sm"
    content-class="space-y-3"
    @toggle="toggle"
  >
    <AsyncState v-if="!data" :state="state" @retry="retry++" />
    <p v-else-if="!data.days.length">Keine bevorstehenden Unterrichtstage.</p>
    <template v-else>
      <p>
        Alle noch bevorstehenden Termine des gewählten Tages werden sofort zur Vertretung freigegeben. Die
        übrigen Tage bleiben dir zugeordnet.
      </p>
      <label
        >Unterrichtstag<USelect
          :model-value="toSelectValue(day)"
          :items="dayItems"
          value-key="value"
          label-key="label"
          class="w-full"
          :disabled="busy"
          @update:model-value="day = fromSelectValue($event)"
      /></label>
      <UButton color="error" variant="solid" :disabled="busy || !day" @click="confirm"
        >Krankmeldung bestätigen</UButton
      >
      <p v-if="error" role="alert">
        {{ error }} Bei einer laufenden Abrechnung bitte die Kursverwaltung kontaktieren.
      </p>
    </template>
  </PortalDisclosure>
</template>
