<script setup lang="ts">
import { ref } from 'vue'
import { useScopedAction } from '~/composables/useScopedAction'
import { relatedLinks } from '~/lib/job-staffing'
import PortalDisclosure from '~/components/atoms/PortalDisclosure.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
const props = defineProps<{ job: string; lms: boolean }>()
const open = ref(false)
const { state, data, retry } = useScopedAction(
  () => (open.value ? props.job + props.lms : undefined),
  (rpc) => relatedLinks(rpc, props.job, props.lms),
)
function toggle(value: boolean) {
  open.value = value
}
</script>
<template>
  <PortalDisclosure
    :open="open"
    label="Kurs und Chats"
    class="rounded-lg text-sm"
    content-class="space-y-2"
    @toggle="toggle"
  >
    <AsyncState v-if="!data" :state="state" @retry="retry++" />
    <nav v-else class="grid gap-1" aria-label="Zum Auftrag">
      <UButton
        v-if="data.course"
        :to="{ path: '/courses', query: { run: data.course, view: 'course' } }"
        color="neutral"
        variant="outline"
        >Kurs öffnen</UButton
      >
      <UButton
        v-for="room in data.rooms"
        :key="room.id"
        :to="{ path: '/chat', query: { room: room.id } }"
        color="neutral"
        variant="outline"
        >{{ room.kind === 'lecturer_course' ? 'Lehrkräfte-Chat' : 'Teilnehmenden-Chat' }}</UButton
      >
      <UButton v-if="data.course" :to="'/readiness/' + data.course" color="neutral" variant="outline"
        >Bereitschaft prüfen</UButton
      >
      <p v-if="!data.course && !data.rooms.length">Keine Verknüpfungen verfügbar.</p>
    </nav>
  </PortalDisclosure>
</template>
