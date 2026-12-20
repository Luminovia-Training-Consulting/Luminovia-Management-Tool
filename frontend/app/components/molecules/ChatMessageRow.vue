<script setup lang="ts">
import { Paperclip, Reply } from 'lucide-vue-next'
import Button from '~/components/ui/Button.vue'
import Badge from '~/components/ui/Badge.vue'
import { chatTime, type ChatMessage } from '~/lib/chat-history'

defineProps<{ message: ChatMessage; mine: boolean; busy: boolean }>()
defineEmits<{ reply: [id: string]; download: [id: string] }>()
</script>

<template>
  <li class="flex" :class="{ 'justify-end': mine }">
    <article
      class="max-w-[90%] space-y-1.5 rounded-xl border p-3 text-sm wrap-anywhere md:max-w-[80%]"
      :class="mine ? 'bg-accent text-accent-foreground' : 'bg-card text-card-foreground'"
    >
      <header class="flex flex-wrap items-baseline gap-x-3 gap-y-1">
        <strong class="text-xs">{{ mine ? 'Du' : message.sender_name }}</strong>
        <time :datetime="message.created_at" class="text-xs text-muted-foreground">
          {{ chatTime(message.created_at)
          }}{{ !message.deleted_at && message.edited_at ? ' · bearbeitet' : '' }}
        </time>
      </header>
      <p v-if="message.deleted_at" class="italic text-muted-foreground">Nachricht gelöscht</p>
      <template v-else>
        <blockquote v-if="message.reply" class="border-s-2 ps-2 text-xs text-muted-foreground">
          <strong>{{ message.reply.sender_name }}</strong>
          <p class="line-clamp-3">{{ message.reply.body }}</p>
        </blockquote>
        <p v-if="message.body" class="whitespace-pre-wrap">{{ message.body }}</p>
        <div class="flex flex-wrap gap-1">
          <Button
            v-if="message.document_id"
            variant="outline"
            size="sm"
            :disabled="busy"
            @click="$emit('download', message.id)"
          >
            <Paperclip aria-hidden="true" />Anhang laden
          </Button>
          <Button variant="ghost" size="sm" :disabled="busy" @click="$emit('reply', message.id)">
            <Reply aria-hidden="true" />Antworten
          </Button>
        </div>
        <ul v-if="message.reactions.length" class="flex flex-wrap gap-1" aria-label="Reaktionen">
          <li v-for="reaction in message.reactions" :key="reaction.emoji">
            <Badge variant="secondary">{{ reaction.emoji }} {{ reaction.count }}</Badge>
          </li>
        </ul>
      </template>
    </article>
  </li>
</template>
