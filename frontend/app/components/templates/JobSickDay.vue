<script setup lang="ts">
import { ref, watch } from 'vue'
import { useScopedAction } from '~/composables/useScopedAction'
import { readAllocation, type Allocation } from '~/lib/orders'
import { reportIllness, teachingDays } from '~/lib/job-sick-day'
import Button from '~/components/ui/Button.vue'
import Select from '~/components/ui/Select.vue'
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
watch(data, () => {
  day.value = ''
})
function toggle(e: Event) {
  open.value = (e.currentTarget as HTMLDetailsElement).open
}
function confirm() {
  void run(
    (rpc, source, key) => reportIllness(rpc, source.assignment, props.zone, day.value, key),
    () => emit('released'),
  )
}
</script>
<template>
  <details class="space-y-3 rounded-lg border p-3 text-sm" @toggle="toggle">
    <summary class="cursor-pointer font-medium">Für einen Unterrichtstag krankmelden</summary>
    <AsyncState v-if="!data" :state="state" @retry="retry++" />
    <p v-else-if="!data.days.length">Keine bevorstehenden Unterrichtstage.</p>
    <template v-else>
      <p>
        Alle noch bevorstehenden Termine des gewählten Tages werden sofort zur Vertretung freigegeben. Die
        übrigen Tage bleiben dir zugeordnet.
      </p>
      <label
        >Unterrichtstag<Select v-model="day" :disabled="busy"
          ><option value="">Bitte auswählen</option>
          <option v-for="item in data.days" :key="item.date" :value="item.date">
            {{ item.label }}
          </option></Select
        ></label
      >
      <Button variant="destructive" :disabled="busy || !day" @click="confirm">Krankmeldung bestätigen</Button>
      <p v-if="error" role="alert">
        {{ error }} Bei einer laufenden Abrechnung bitte die Kursverwaltung kontaktieren.
      </p>
    </template>
  </details>
</template>
