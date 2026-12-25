<script setup lang="ts">
import type { CompanyContact } from '~/lib/company-directory'

defineProps<{
  targets: CompanyContact[]
  busy?: boolean
}>()

const emit = defineEmits<{
  close: []
  confirm: []
}>()
</script>

<template>
  <UModal
    :open="targets.length > 0"
    :title="targets.length === 1 ? 'Ansprechperson archivieren' : 'Ansprechpersonen archivieren'"
    :description="
      targets.length === 1
        ? targets[0]?.name || 'Ohne Namen'
        : `${targets.length} ausgewählte Ansprechpersonen`
    "
    :dismissible="!busy"
    @update:open="!$event && emit('close')"
  >
    <template #body>
      <div class="grid gap-3 text-sm">
        <UAlert
          color="warning"
          variant="subtle"
          description="Archivierte Ansprechpersonen können nicht mehr als Standardkontakt für neue Zuordnungen ausgewählt werden."
        />
        <ul
          v-if="targets.length > 1"
          class="max-h-40 space-y-1 overflow-y-auto rounded-lg border border-hairline bg-surface-muted/40 p-3 text-xs"
        >
          <li v-for="target in targets" :key="target.id">
            {{ target.name || 'Ohne Namen' }}
          </li>
        </ul>
      </div>
    </template>
    <template #footer>
      <div class="flex w-full flex-wrap justify-end gap-2">
        <UButton color="neutral" variant="outline" @click="emit('close')">Abbrechen</UButton>
        <UButton color="error" variant="solid" :disabled="busy" @click="emit('confirm')">
          Archivierung bestätigen
        </UButton>
      </div>
    </template>
  </UModal>
</template>
