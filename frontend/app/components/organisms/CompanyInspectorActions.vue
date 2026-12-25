<script setup lang="ts">
import type { Company } from '~/lib/company-directory'

defineProps<{
  selected: Company
  hasDetail: boolean
  canDeleteOrganisation: boolean
  confirmingBlock: boolean
  blocking?: boolean
  blockError?: string
}>()

const emit = defineEmits<{
  startEdit: []
  'update:confirmingBlock': [value: boolean]
  confirmBlock: []
  deleteOrganisation: []
}>()
</script>

<template>
  <div class="grid gap-2">
    <div class="flex flex-wrap items-center gap-2">
      <UButton color="neutral" variant="outline" :disabled="blocking" @click="emit('startEdit')"
        >Unternehmen bearbeiten</UButton
      >
      <template v-if="!confirmingBlock">
        <UButton
          v-if="selected.archived_at"
          color="neutral"
          variant="outline"
          icon="i-lucide-circle-check"
          :disabled="blocking"
          @click="emit('update:confirmingBlock', true)"
        >
          Unternehmen entsperren
        </UButton>
        <UButton
          v-else
          color="neutral"
          variant="outline"
          icon="i-lucide-ban"
          class="border-danger/40 text-danger hover:bg-danger/10 hover:text-danger"
          :disabled="blocking"
          @click="emit('update:confirmingBlock', true)"
        >
          Unternehmen sperren
        </UButton>
        <UButton
          v-if="hasDetail && canDeleteOrganisation"
          color="error"
          variant="solid"
          icon="i-lucide-trash-2"
          :disabled="blocking"
          @click="emit('deleteOrganisation')"
        >
          Endgültig löschen
        </UButton>
      </template>
    </div>
    <div
      v-if="confirmingBlock"
      class="flex flex-wrap items-center gap-2 rounded-lg border border-hairline bg-canvas p-3 text-sm"
    >
      <p class="w-full wrap-anywhere">
        {{
          selected.archived_at
            ? `${selected.name} wieder freigeben?`
            : `${selected.name} sperren? Gesperrte Unternehmen bleiben im Verzeichnis sichtbar.`
        }}
      </p>
      <UButton
        size="sm"
        :color="selected.archived_at ? 'primary' : 'error'"
        variant="solid"
        :disabled="blocking"
        @click="emit('confirmBlock')"
      >
        {{ selected.archived_at ? 'Entsperrung bestätigen' : 'Sperrung bestätigen' }}
      </UButton>
      <UButton
        size="sm"
        color="neutral"
        variant="outline"
        :disabled="blocking"
        @click="emit('update:confirmingBlock', false)"
      >
        Abbrechen
      </UButton>
    </div>
    <UAlert v-if="blockError" color="error" variant="subtle" role="alert" :description="blockError" />
  </div>
</template>
