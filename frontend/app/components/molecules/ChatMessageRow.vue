<script setup lang="ts">
import { Paperclip, Reply, Link2, Ellipsis } from 'lucide-vue-next'
import Button from '~/components/ui/Button.vue'
import Badge from '~/components/ui/Badge.vue'
import { chatTime, type ChatMessage } from '~/lib/chat-history'

defineProps<{ message: ChatMessage; mine: boolean; busy: boolean; anchor?: string }>()
defineEmits<{ options: [id: string]; context: [id: string]; reply: [id: string]; download: [id: string] }>()
</script>

<template>
  <li class="list-row-virtual flex" :class="{ 'justify-end': mine }">
    <article
      :aria-current="anchor === message.id ? 'true' : undefined"
      class="aria-current:ring-2 aria-current:ring-ring max-w-[90%] space-y-1.5 rounded-xl border p-3 text-sm wrap-anywhere md:max-w-[80%]"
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
        <Button
          v-if="message.reply"
          type="button"
          variant="ghost"
          :disabled="busy"
          class="h-auto w-full justify-start border-s-2 px-2 py-1 text-start text-xs text-muted-foreground"
          @click="$emit('context', message.reply.id)"
        >
          <span class="min-w-0"
            ><span class="sr-only">Ursprüngliche Nachricht öffnen · </span>
            <strong>{{ message.reply.sender_name }}</strong>
            <span class="line-clamp-2">{{ message.reply.body || 'Anhang' }}</span></span
          >
        </Button>
        <p v-if="message.mentions?.length" class="text-xs font-medium text-primary">
          {{ message.mentions.map((m) => '@' + m.display_name).join(' ') }}
        </p>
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
          <Button
            v-if="anchor === undefined"
            variant="ghost"
            size="sm"
            :disabled="busy"
            @click="$emit('reply', message.id)"
          >
            <Reply aria-hidden="true" />Antworten
          </Button>
          <Button
            v-if="anchor === undefined"
            variant="ghost"
            size="icon"
            :disabled="busy"
            aria-label="Nachricht im Kontext öffnen"
            @click="$emit('context', message.id)"
          >
            <Link2 aria-hidden="true" />
          </Button>
          <Button
            v-if="anchor === undefined"
            variant="ghost"
            size="icon"
            aria-label="Nachrichtenaktionen"
            :disabled="busy"
            @click="$emit('options', message.id)"
            ><Ellipsis aria-hidden="true"
          /></Button>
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
