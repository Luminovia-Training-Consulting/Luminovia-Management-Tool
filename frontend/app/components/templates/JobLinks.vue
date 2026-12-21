<script setup lang="ts">
import { ref } from 'vue'
import { RouterLink } from 'vue-router'
import { useScopedAction } from '~/composables/useScopedAction'
import { relatedLinks } from '~/lib/job-staffing'
import Button from '~/components/ui/Button.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
const props = defineProps<{ job: string; lms: boolean }>()
const open = ref(false)
const { state, data, retry } = useScopedAction(
  () => (open.value ? props.job + props.lms : undefined),
  (rpc) => relatedLinks(rpc, props.job, props.lms),
)
function toggle(e: Event) {
  open.value = (e.currentTarget as HTMLDetailsElement).open
}
</script>
<template>
  <details class="space-y-2 rounded-lg border p-3 text-sm" @toggle="toggle">
    <summary class="cursor-pointer font-medium">Kurs und Chats</summary>
    <AsyncState v-if="!data" :state="state" @retry="retry++" />
    <nav v-else class="grid gap-1" aria-label="Zum Auftrag">
      <Button v-if="data.course" variant="outline" as-child
        ><RouterLink :to="'/courses/' + data.course + '/workspace'">Kurs öffnen</RouterLink></Button
      >
      <Button v-for="room in data.rooms" :key="room.id" variant="outline" as-child
        ><RouterLink :to="{ path: '/chat', query: { room: room.id } }">{{
          room.kind === 'lecturer_course' ? 'Lehrkräfte-Chat' : 'Teilnehmenden-Chat'
        }}</RouterLink></Button
      >
      <p v-if="!data.course && !data.rooms.length">Keine Verknüpfungen verfügbar.</p>
    </nav>
  </details>
</template>
