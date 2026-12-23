<script setup lang="ts">
import Disclosure from '~/components/ui/Disclosure.vue'
import { formatDateTimeDe } from '~/lib/format-cache'
import { actions, type Action, type SupportTicket } from '~/lib/support'
import Badge from '~/components/ui/Badge.vue'
import Card from '~/components/ui/Card.vue'
import Button from '~/components/ui/Button.vue'

defineProps<{
  messages: SupportTicket['messages']
  attachments: SupportTicket['attachments']
  events: SupportTicket['events']
  busy: boolean
  loading: boolean
}>()

const emit = defineEmits<{
  download: [item: SupportTicket['attachments'][number]]
}>()
</script>
<template>
  <section v-if="messages.length" class="grid min-w-0 gap-3">
    <h3 class="font-display font-semibold">Verlauf</h3>
    <Card
      v-for="entry in messages"
      :key="entry.id"
      :accent="entry.internal ? 'yellow' : 'blue'"
      :surface="entry.internal ? 'tinted' : 'default'"
      class="list-row-virtual grid min-w-0 gap-1.5 rounded-2xl p-4 wrap-anywhere"
    >
      <div v-if="entry.internal">
        <Badge variant="warning">Interne Notiz</Badge>
      </div>
      <span class="text-sm text-muted-foreground tabular-nums"
        >{{ entry.author_name }} · {{ formatDateTimeDe(entry.created_at) }}</span
      >
      <p class="whitespace-pre-wrap text-sm leading-relaxed">{{ entry.body }}</p></Card
    >
  </section>
  <div v-if="attachments.length" class="grid min-w-0 justify-items-start gap-2">
    <strong class="font-display text-sm font-semibold">Anhänge</strong>
    <Button
      v-for="item in attachments"
      :key="item.id"
      variant="outline"
      shape="pill"
      size="sm"
      class="h-auto max-w-full whitespace-normal wrap-anywhere"
      :disabled="busy || loading"
      @click="emit('download', item)"
      >{{ item.internal ? 'Intern · ' : '' }}{{ item.name }}</Button
    >
  </div>
  <Disclosure v-if="events.length" label="Änderungshistorie">
    <ul class="grid gap-2 py-2 text-sm">
      <li v-for="event in events" :key="event.id" class="list-row-virtual tabular-nums wrap-anywhere">
        {{ formatDateTimeDe(event.created_at) }} · {{ event.actor_name }} ·
        {{ actions[event.action as Action] ?? event.action }} {{ event.new_status }} {{ event.reason }}
      </li>
    </ul>
  </Disclosure>
</template>
