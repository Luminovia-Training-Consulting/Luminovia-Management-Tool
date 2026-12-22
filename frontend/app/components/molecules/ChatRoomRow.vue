<script setup lang="ts">
import { BellOff, ChevronRight, Mail, MessageCircle, Pin, Users } from 'lucide-vue-next'
import Badge from '~/components/ui/Badge.vue'
import Button from '~/components/ui/Button.vue'
import { chatKinds, chatTime, type ChatRoom } from '~/lib/chat-history'
import { toneClass, type Tone } from '~/lib/tones'
import { cn } from '~/lib/utils'

defineProps<{ room: ChatRoom; selected: boolean }>()
defineEmits<{ select: [id: string] }>()

const kindTone: Record<string, Tone> = {
  dm: 'blue',
  course: 'lilac',
  group: 'mint',
  general: 'peach',
}
</script>

<template>
  <Button
    variant="ghost"
    :class="
      cn(
        'h-auto w-full justify-start gap-3 rounded-none p-3.5 text-left transition-colors',
        toneClass[kindTone[room.kind] ?? 'mint'],
        selected && 'bg-tone/10 ring-1 ring-inset ring-tone/30',
      )
    "
    :aria-current="selected ? 'true' : undefined"
    @click="$emit('select', room.id)"
  >
    <span class="flex size-10 shrink-0 items-center justify-center rounded-xl bg-tone/15 text-tone">
      <MessageCircle v-if="room.kind === 'dm'" aria-hidden="true" />
      <Users v-else aria-hidden="true" />
    </span>
    <span class="min-w-0 flex-1">
      <span class="flex items-center gap-1.5">
        <span class="truncate font-display text-sm" :class="{ 'font-bold': room.unread }">{{
          room.title
        }}</span>
        <Pin v-if="room.pinned" class="size-3.5 shrink-0 text-primary" aria-label="Angepinnt" />
        <BellOff
          v-if="room.muted"
          class="size-3.5 shrink-0 text-muted-foreground"
          aria-label="Stummgeschaltet"
        />
      </span>
      <span v-if="room.kind !== 'general'" class="block truncate text-xs text-muted-foreground">{{
        chatKinds[room.kind]
      }}</span>
      <span class="block truncate text-xs font-normal text-muted-foreground">{{
        room.last_message_preview || 'Keine Textvorschau'
      }}</span>
      <time
        v-if="room.last_message_at"
        :datetime="room.last_message_at"
        class="block text-[0.7rem] text-muted-foreground"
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
