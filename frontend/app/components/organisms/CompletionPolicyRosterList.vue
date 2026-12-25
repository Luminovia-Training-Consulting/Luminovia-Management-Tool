<script setup lang="ts">
import type { RosterCompletionEntry } from '~/lib/course-completion-policy'

defineProps<{
  roster: RosterCompletionEntry[]
  canManage: boolean
  hasPolicy: boolean
  requiresVerification: boolean
  requiresAssignment: boolean
  readOnly?: boolean
  busy: boolean
  disabled?: boolean
}>()

const emit = defineEmits<{
  pin: [member: RosterCompletionEntry]
  action: [
    payload: {
      kind: 'verify' | 'exception' | 'revoke'
      userId: string
      name: string
      certificateId?: string
      requirement?: 'assignment' | 'competency'
      accepted?: boolean
    },
  ]
}>()
</script>
<template>
  <div v-if="roster.length" class="grid gap-2">
    <h4 class="text-sm font-semibold">Teilnehmende &amp; Bescheinigungen</h4>
    <div
      v-for="member in roster"
      :key="member.user_id"
      class="flex flex-wrap items-center justify-between gap-2 rounded-xl border border-default bg-elevated p-3 text-xs"
    >
      <div class="flex flex-wrap items-center gap-2">
        <span class="font-medium">{{ member.name }}</span>
        <UBadge :color="member.completion_id ? 'success' : 'neutral'" variant="subtle">
          {{ member.completion_id ? 'Bescheinigung aktiv' : member.status }}
        </UBadge>
      </div>
      <div v-if="!readOnly" class="flex flex-wrap gap-1.5">
        <UButton
          v-if="canManage && hasPolicy && !member.completion_id"
          size="xs"
          color="neutral"
          variant="outline"
          :disabled="busy || disabled"
          @click="emit('pin', member)"
        >
          Richtlinie zuweisen
        </UButton>
        <UButton
          v-if="requiresVerification && !member.completion_id"
          size="xs"
          color="neutral"
          variant="outline"
          :disabled="busy || disabled"
          @click="
            emit('action', { kind: 'verify', userId: member.user_id, name: member.name, accepted: true })
          "
        >
          Bestätigen
        </UButton>
        <UButton
          v-if="canManage && requiresAssignment && !member.completion_id"
          size="xs"
          color="neutral"
          variant="outline"
          :disabled="busy || disabled"
          @click="
            emit('action', {
              kind: 'exception',
              userId: member.user_id,
              name: member.name,
              requirement: 'assignment',
              accepted: true,
            })
          "
        >
          Aufgaben-Ausnahme
        </UButton>
        <UButton
          v-if="member.completion_id"
          size="xs"
          color="error"
          variant="outline"
          icon="i-lucide-ban"
          :disabled="busy || disabled"
          @click="
            emit('action', {
              kind: 'revoke',
              userId: member.user_id,
              name: member.name,
              certificateId: member.completion_id,
            })
          "
        >
          Widerrufen
        </UButton>
      </div>
    </div>
  </div>
</template>
