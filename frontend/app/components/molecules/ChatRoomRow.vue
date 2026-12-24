<script setup lang="ts">
import { formatChatBodyPreview } from '~/components/molecules/ChatMessageRow.vue'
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
const kindBadge: Record<string, { label: string; color: 'primary' | 'info' | 'success' | 'warning' }> = {
  general: { label: 'Teamraum', color: 'warning' },
  lecturer_course: { label: 'Intern · Dozierende', color: 'primary' },
  participant_course: { label: 'Kurs · Teilnehmende', color: 'success' },
}
</script>

<template>
  <div class="list-row-virtual flex items-stretch">
    <UCheckbox
      v-if="selectMode"
      class="shrink-0 self-center px-3"
      :model-value="Boolean(checked)"
      :aria-label="room.title + ' auswählen'"
      @update:model-value="$emit('toggle', room.id)"
    />
    <UButton
      color="neutral"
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
        <UIcon v-if="room.kind === 'dm'" name="i-lucide-message-circle" class="size-4" aria-hidden="true" />
        <UIcon v-else name="i-lucide-users" class="size-4" aria-hidden="true" />
      </span>
      <span class="min-w-0 flex-1">
        <span class="flex items-center gap-1.5">
          <span class="truncate font-display text-sm" :class="{ 'font-bold': room.unread }">{{
            room.title
          }}</span>
          <UIcon
            v-if="room.pinned"
            name="i-lucide-pin"
            class="size-3.5 shrink-0 text-primary"
            aria-label="Angepinnt"
          />
          <UIcon
            v-if="room.muted"
            name="i-lucide-bell-off"
            class="size-3.5 shrink-0 text-muted-foreground"
            aria-label="Stummgeschaltet"
          />
        </span>
        <span v-if="kindBadge[room.kind]" class="mt-0.5 block">
          <UBadge :color="kindBadge[room.kind]!.color" variant="subtle" class="px-1.5 py-0 text-[0.625rem]">
            {{ kindBadge[room.kind]!.label }}
          </UBadge>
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
      <UBadge
        v-if="room.unread"
        color="primary"
        variant="subtle"
        :aria-label="room.unread_count ? room.unread_count + ' ungelesen' : 'Als ungelesen markiert'"
      >
        <template v-if="room.unread_count">{{ room.unread_count }}</template>
        <UIcon v-else name="i-lucide-mail" class="size-3.5" aria-hidden="true" />
      </UBadge>
      <UIcon
        v-else
        name="i-lucide-chevron-right"
        class="size-4 shrink-0 text-muted-foreground"
        aria-hidden="true"
      />
    </UButton>
    <UButton
      v-if="!selectMode"
      color="neutral"
      variant="ghost"
      size="sm"
      square
      icon="i-lucide-trash-2"
      class="my-auto me-2 shrink-0 text-muted-foreground hover:text-destructive"
      :aria-label="'Chat für mich löschen: ' + room.title"
      title="Chat für mich löschen"
      :disabled="busy"
      @click="$emit('remove', room.id)"
    />
  </div>
</template>
