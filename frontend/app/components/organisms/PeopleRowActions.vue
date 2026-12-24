<script setup lang="ts">
import { FileSignature, KeyRound, MoreHorizontal, ShieldCheck, Trash2, UserPen } from 'lucide-vue-next'
import { computed } from 'vue'
import Button from '~/components/ui/Button.vue'
import DropdownMenu, { type MenuActionItem } from '~/components/ui/DropdownMenu.vue'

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

const menuItems = computed<MenuActionItem[]>(() => {
  const items: MenuActionItem[] = []
  if (props.canEditProfile) {
    items.push({ key: 'profile', label: 'Profil bearbeiten', icon: UserPen, disabled: props.blocked })
  }
  if (props.canManageTakeover) {
    items.push({ key: 'takeover', label: 'Buchungsausnahme', icon: ShieldCheck, disabled: props.blocked })
  }
  if (props.canManageContracts) {
    items.push({
      key: 'contracts',
      label: 'Verträge verwalten',
      icon: FileSignature,
      disabled: props.blocked,
    })
  }
  if (props.canEditApi) {
    items.push({ key: 'api', label: 'API-Zugriff', icon: KeyRound, disabled: props.blocked })
  }
  if (props.canDeleteAccount) {
    items.push({
      key: 'delete',
      label: 'Account endgültig löschen',
      icon: Trash2,
      destructive: true,
      separatorBefore: items.length > 0,
      disabled: props.blocked,
    })
  }
  return items
})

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
</script>

<template>
  <div
    v-if="canEditRoles || isSecondaryEditing || menuItems.length"
    class="flex flex-wrap items-center gap-2 px-5 pb-4"
  >
    <Button
      v-if="canEditRoles"
      variant="outline"
      size="sm"
      shape="pill"
      :disabled="blocked"
      @click="emit('toggle-edit', editing === personId ? '' : personId)"
      >{{ editing === personId ? 'Rollen schließen' : 'Rollen bearbeiten' }}</Button
    >
    <Button
      v-if="isSecondaryEditing"
      variant="ghost"
      size="sm"
      shape="pill"
      :disabled="blocked"
      @click="emit('toggle-edit', '')"
      >Bearbeitung schließen</Button
    >
    <DropdownMenu v-if="menuItems.length" :items="menuItems" @select="onSelect">
      <template #trigger>
        <Button variant="outline" size="sm" shape="pill" aria-label="Weitere Aktionen" :disabled="blocked">
          <MoreHorizontal class="size-4" aria-hidden="true" />
          Weitere Aktionen
        </Button>
      </template>
    </DropdownMenu>
  </div>
</template>
