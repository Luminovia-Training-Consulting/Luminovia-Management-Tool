<script setup lang="ts">
import AsyncState from '~/components/molecules/AsyncState.vue'
import { fromSelectValue, toSelectValue, type PortalSelectItem } from '~/lib/select-items'

defineProps<{
  open: boolean
  selectedCount: number
  loading: boolean
  busy: boolean
  error: string
  roleItems: PortalSelectItem[]
  modeItems: PortalSelectItem[]
  orgItems: PortalSelectItem[]
}>()

const selectedRole = defineModel<string>('selectedRole', { required: true })
const mode = defineModel<'add' | 'replace' | 'remove'>('mode', { required: true })
const org = defineModel<string>('org', { required: true })

const emit = defineEmits<{
  close: []
  modeChange: [value: unknown]
  confirm: []
}>()
</script>

<template>
  <UModal
    :open="open"
    title="Rollen für ausgewählte Konten anpassen"
    :description="`${selectedCount} ausgewählte Konten (eigenes Konto ausgenommen).`"
    :dismissible="!busy"
    @update:open="!$event && !busy && emit('close')"
  >
    <template #body>
      <AsyncState v-if="loading" state="loading" />
      <form v-else id="bulk-role-form" class="grid gap-3 text-sm" @submit.prevent="emit('confirm')">
        <label class="grid gap-1 font-medium">
          Rolle
          <USelect
            :model-value="toSelectValue(selectedRole)"
            :items="roleItems"
            value-key="value"
            label-key="label"
            :disabled="busy"
            class="w-full"
            @update:model-value="selectedRole = fromSelectValue($event)"
          />
        </label>
        <label class="grid gap-1 font-medium">
          Modus
          <USelect
            :model-value="toSelectValue(mode)"
            :items="modeItems"
            value-key="value"
            label-key="label"
            :disabled="busy"
            class="w-full"
            @update:model-value="emit('modeChange', $event)"
          />
        </label>
        <label v-if="selectedRole === 'client' && mode !== 'remove'" class="grid gap-1 font-medium">
          Unternehmen (für neue Kundenkonten)
          <USelect
            :model-value="toSelectValue(org)"
            :items="orgItems"
            value-key="value"
            label-key="label"
            :disabled="busy"
            class="w-full"
            @update:model-value="org = fromSelectValue($event)"
          />
        </label>
        <UAlert v-if="error" color="error" variant="subtle" role="alert" :description="error" />
      </form>
    </template>
    <template #footer>
      <div class="flex w-full flex-wrap justify-end gap-2">
        <UButton
          color="neutral"
          variant="outline"
          class="rounded-full"
          :disabled="busy"
          @click="emit('close')"
        >
          Abbrechen
        </UButton>
        <UButton
          type="submit"
          form="bulk-role-form"
          color="primary"
          variant="solid"
          class="rounded-full"
          :disabled="busy || loading || !selectedRole"
        >
          Rollen anwenden
        </UButton>
      </div>
    </template>
  </UModal>
</template>
