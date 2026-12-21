<script setup lang="ts">
import { BellOff, ChevronRight, Mail, MessageCircle, Pin, Users } from 'lucide-vue-next'
import Badge from '~/components/ui/Badge.vue'
import Button from '~/components/ui/Button.vue'
import { chatKinds, chatTime, type ChatRoom } from '~/lib/chat-history'

defineProps<{ room: ChatRoom; selected: boolean }>()
defineEmits<{ select: [id: string] }>()
</script>

<template>
  <Button
    variant="ghost"
    class="h-auto w-full justify-start gap-3 rounded-none p-3 text-left"
    :class="{ 'bg-accent': selected }"
    :aria-current="selected ? 'true' : undefined"
    @click="$emit('select', room.id)"
  >
    <span
      class="flex size-9 shrink-0 items-center justify-center rounded-full bg-secondary text-secondary-foreground"
    >
      <MessageCircle v-if="room.kind === 'dm'" aria-hidden="true" />
      <Users v-else aria-hidden="true" />
    </span>
    <span class="min-w-0 flex-1">
      <span class="flex items-center gap-1">
        <span class="truncate" :class="{ 'font-bold': room.unread }">{{ room.title }}</span>
        <Pin v-if="room.pinned" class="shrink-0 text-primary" aria-label="Angepinnt" />
        <BellOff v-if="room.muted" class="shrink-0 text-muted-foreground" aria-label="Stummgeschaltet" />
      </span>
      <span v-if="room.kind !== 'general'" class="block truncate text-xs text-muted-foreground">{{
        chatKinds[room.kind]
      }}</span>
      <span class="block truncate font-normal text-muted-foreground">{{
        room.last_message_preview || 'Keine Textvorschau'
      }}</span>
      <time
        v-if="room.last_message_at"
        :datetime="room.last_message_at"
        class="block text-xs text-muted-foreground"
        >{{ chatTime(room.last_message_at) }}</time
      >
    </span>
    <Badge
      v-if="room.unread"
      :aria-label="room.unread_count ? room.unread_count + ' ungelesen' : 'Als ungelesen markiert'"
    >
      <template v-if="room.unread_count">{{ room.unread_count }}</template>
      <Mail v-else aria-hidden="true" />
    </Badge>
    <ChevronRight v-else class="shrink-0 text-muted-foreground" aria-hidden="true" />
  </Button>
</template>
