<script setup lang="ts">
import { BellOff, ChevronRight, Mail, MessageCircle, Pin, Trash2, Users } from 'lucide-vue-next'
import { formatChatBodyPreview } from '~/components/molecules/ChatMessageRow.vue'
import Checkbox from '~/components/ui/Checkbox.vue'
import Badge from '~/components/ui/Badge.vue'
import Button from '~/components/ui/Button.vue'
import { chatKinds, chatTime, type ChatRoom } from '~/lib/chat-history'
import { toneClass, type Tone } from '~/lib/tones'
import { cn } from '~/lib/utils'

defineProps<{ room: ChatRoom; selected: boolean; selectMode?: boolean; checked?: boolean; busy?: boolean }>()
defineEmits<{ select: [id: string]; remove: [id: string]; toggle: [id: string] }>()

const kindTone: Record<string, Tone> = {
  dm: 'blue',
  topic: 'sky',
  lecturer_course: 'lilac',
  participant_course: 'mint',
  general: 'peach',
}
const kindBadge: Record<string, { label: string; variant: 'tone' | 'info' | 'success' | 'warning' }> = {
  general: { label: 'Teamraum', variant: 'warning' },
  lecturer_course: { label: 'Intern · Dozierende', variant: 'tone' },
  participant_course: { label: 'Kurs · Teilnehmende', variant: 'success' },
}
</script>

<template>
  <div class="list-row-virtual flex items-stretch">
    <Checkbox
      v-if="selectMode"
      class="shrink-0 px-3"
      :model-value="checked"
      :aria-label="room.title + ' auswählen'"
      @update:model-value="$emit('toggle', room.id)"
    />
    <Button
      variant="ghost"
      :class="
        cn(
          'h-auto min-w-0 flex-1 justify-start gap-3 rounded-none p-3 text-left transition-colors',
          toneClass[kindTone[room.kind] ?? 'sky'],
          selected && 'bg-tone/10 ring-1 ring-inset ring-tone/30',
        )
      "
      :aria-current="selected ? 'true' : undefined"
      @click="selectMode ? $emit('toggle', room.id) : $emit('select', room.id)"
    >
      <span class="flex size-9 shrink-0 items-center justify-center rounded-xl bg-tone/15 text-tone">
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
        <span v-if="kindBadge[room.kind]" class="mt-0.5 block">
          <Badge :variant="kindBadge[room.kind]!.variant" class="px-1.5 py-0 text-[0.625rem]">
            {{ kindBadge[room.kind]!.label }}
          </Badge>
        </span>
        <span v-else-if="room.kind !== 'general'" class="block truncate text-xs text-muted-foreground">{{
          chatKinds[room.kind]
        }}</span>
        <span class="block truncate text-xs font-normal text-muted-foreground">{{
          room.last_message_preview ? formatChatBodyPreview(room.last_message_preview) : 'Keine Textvorschau'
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
    <Button
      v-if="!selectMode"
      variant="ghost"
      size="icon-sm"
      class="my-auto me-2 shrink-0 text-muted-foreground hover:text-destructive"
      :aria-label="'Chat für mich löschen: ' + room.title"
      title="Chat für mich löschen"
      :disabled="busy"
      @click="$emit('remove', room.id)"
      ><Trash2 aria-hidden="true"
    /></Button>
  </div>
</template>
