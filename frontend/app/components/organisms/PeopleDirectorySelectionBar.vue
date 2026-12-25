<script setup lang="ts">
import BulkSelectionBar from '~/components/molecules/BulkSelectionBar.vue'

defineProps<{
  count: number
  total: number
  busy: boolean
  hasEmails: boolean
  copiedBulk: string | null
  accounts: boolean
  canManage: boolean
  canEditRoles: boolean
  canResend: boolean
  canDeleteAccounts: boolean
}>()

const emit = defineEmits<{
  selectAll: []
  clear: []
  copy: [kind: 'emails' | 'ids']
  activate: []
  deactivate: []
  openBulkRole: []
  bulkResend: []
  bulkDelete: []
}>()
</script>

<template>
  <BulkSelectionBar
    :count="count"
    :total="total"
    :busy="busy"
    always-show
    @select-all="emit('selectAll')"
    @clear="emit('clear')"
  >
    <template #actions>
      <template v-if="count">
        <UButton
          v-if="hasEmails"
          color="neutral"
          variant="outline"
          size="sm"
          :icon="copiedBulk === 'emails' ? 'i-lucide-check' : 'i-lucide-copy'"
          class="min-h-9 rounded-full"
          :disabled="busy"
          @click="emit('copy', 'emails')"
        >
          {{ copiedBulk === 'emails' ? 'Kopiert' : 'E-Mails kopieren' }}
        </UButton>
        <UButton
          color="neutral"
          variant="outline"
          size="sm"
          :icon="copiedBulk === 'ids' ? 'i-lucide-check' : 'i-lucide-copy'"
          class="min-h-9 rounded-full"
          :disabled="busy"
          @click="emit('copy', 'ids')"
        >
          {{ copiedBulk === 'ids' ? 'Kopiert' : 'IDs kopieren' }}
        </UButton>
        <template v-if="accounts && canManage">
          <UButton
            color="neutral"
            variant="outline"
            size="sm"
            class="min-h-9 rounded-full"
            :disabled="busy"
            @click="emit('activate')"
          >
            Ausgewählte aktivieren
          </UButton>
          <UButton
            color="error"
            variant="solid"
            size="sm"
            class="min-h-9 rounded-full"
            :disabled="busy"
            @click="emit('deactivate')"
          >
            Ausgewählte deaktivieren
          </UButton>
          <UButton
            v-if="canEditRoles"
            color="neutral"
            variant="outline"
            size="sm"
            class="min-h-9 rounded-full"
            :disabled="busy"
            @click="emit('openBulkRole')"
          >
            Rolle zuweisen
          </UButton>
          <UButton
            v-if="canResend"
            color="primary"
            variant="soft"
            size="sm"
            class="min-h-9 rounded-full"
            :disabled="busy"
            @click="emit('bulkResend')"
          >
            Bestätigungsmail erneut senden
          </UButton>
          <UButton
            v-if="canDeleteAccounts"
            color="error"
            variant="solid"
            size="sm"
            class="min-h-9 rounded-full"
            :disabled="busy"
            @click="emit('bulkDelete')"
          >
            Endgültig löschen ({{ count }})
          </UButton>
        </template>
      </template>
    </template>
  </BulkSelectionBar>
</template>
