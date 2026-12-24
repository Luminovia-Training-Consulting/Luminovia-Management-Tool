<script setup lang="ts">
import type { DropdownMenuItem } from '@nuxt/ui'
import { computed } from 'vue'

const props = defineProps<{
  personId: string
  canEditProfile: boolean
  canEditApi: boolean
  canEditRoles: boolean
  canManageContracts: boolean
  canManageTakeover?: boolean
  canDeleteAccount?: boolean
  useProfileDialog?: boolean
  editing: string
  blocked: boolean
}>()

const emit = defineEmits<{
  'toggle-edit': [key: string]
  'edit-profile': []
  'open-contracts': [personId: string]
  'delete-account': []
}>()

const isSecondaryEditing = computed(
  () =>
    props.editing === 'profile-' + props.personId ||
    props.editing === 'api-' + props.personId ||
    props.editing === 'takeover-' + props.personId,
)

function onSelect(key: string) {
  switch (key) {
    case 'profile':
      if (props.useProfileDialog) {
        emit('edit-profile')
        return
      }
      emit('toggle-edit', props.editing === 'profile-' + props.personId ? '' : 'profile-' + props.personId)
      return
    case 'takeover':
      emit('toggle-edit', props.editing === 'takeover-' + props.personId ? '' : 'takeover-' + props.personId)
      return
    case 'contracts':
      emit('open-contracts', props.personId)
      return
    case 'api':
      emit('toggle-edit', props.editing === 'api-' + props.personId ? '' : 'api-' + props.personId)
      return
    case 'delete':
      emit('delete-account')
      return
  }
}

const menuItems = computed<DropdownMenuItem[][]>(() => {
  const primary: DropdownMenuItem[] = []
  if (props.canEditProfile) {
    primary.push({
      label: 'Profil bearbeiten',
      icon: 'i-lucide-user-pen',
      disabled: props.blocked,
      onSelect: () => onSelect('profile'),
    })
  }
  if (props.canManageTakeover) {
    primary.push({
      label: 'Buchungsausnahme',
      icon: 'i-lucide-shield-check',
      disabled: props.blocked,
      onSelect: () => onSelect('takeover'),
    })
  }
  if (props.canManageContracts) {
    primary.push({
      label: 'Verträge verwalten',
      icon: 'i-lucide-file-signature',
      disabled: props.blocked,
      onSelect: () => onSelect('contracts'),
    })
  }
  if (props.canEditApi) {
    primary.push({
      label: 'API-Zugriff',
      icon: 'i-lucide-key-round',
      disabled: props.blocked,
      onSelect: () => onSelect('api'),
    })
  }
  const groups: DropdownMenuItem[][] = []
  if (primary.length) groups.push(primary)
  if (props.canDeleteAccount) {
    groups.push([
      {
        label: 'Account endgültig löschen',
        icon: 'i-lucide-trash-2',
        color: 'error',
        disabled: props.blocked,
        onSelect: () => onSelect('delete'),
      },
    ])
  }
  return groups
})
</script>

<template>
  <div
    v-if="canEditRoles || isSecondaryEditing || menuItems.length"
    class="flex flex-wrap items-center gap-2 px-5 pb-4"
  >
    <UButton
      v-if="canEditRoles"
      color="neutral"
      variant="outline"
      size="sm"
      class="rounded-full"
      :disabled="blocked"
      @click="emit('toggle-edit', editing === personId ? '' : personId)"
      >{{ editing === personId ? 'Rollen schließen' : 'Rollen bearbeiten' }}</UButton
    >
    <UButton
      v-if="isSecondaryEditing"
      color="neutral"
      variant="ghost"
      size="sm"
      class="rounded-full"
      :disabled="blocked"
      @click="emit('toggle-edit', '')"
      >Bearbeitung schließen</UButton
    >
    <UDropdownMenu v-if="menuItems.length" :items="menuItems" :content="{ align: 'end', sideOffset: 6 }">
      <UButton
        type="button"
        color="neutral"
        variant="outline"
        size="sm"
        class="rounded-full"
        icon="i-lucide-more-horizontal"
        aria-label="Weitere Aktionen"
        :disabled="blocked"
      >
        Weitere Aktionen
      </UButton>
    </UDropdownMenu>
  </div>
</template>
