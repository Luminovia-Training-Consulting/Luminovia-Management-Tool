<script setup lang="ts">
import Button from '~/components/ui/Button.vue'

defineProps<{
  personId: string
  canEditProfile: boolean
  canEditApi: boolean
  canEditRoles: boolean
  canManageContracts: boolean
  editing: string
  blocked: boolean
}>()

defineEmits<{
  'toggle-edit': [key: string]
}>()
</script>

<template>
  <div class="flex flex-wrap gap-2 px-5 pb-4">
    <Button
      v-if="canEditProfile"
      variant="outline"
      size="sm"
      :disabled="blocked"
      @click="$emit('toggle-edit', editing === 'profile-' + personId ? '' : 'profile-' + personId)"
      >{{ editing === 'profile-' + personId ? 'Profil schließen' : 'Profil bearbeiten' }}</Button
    >
    <Button
      v-if="canEditApi"
      variant="outline"
      size="sm"
      :disabled="blocked"
      @click="$emit('toggle-edit', editing === 'api-' + personId ? '' : 'api-' + personId)"
      >{{ editing === 'api-' + personId ? 'API schließen' : 'API-Zugriff' }}</Button
    >
    <Button
      v-if="canEditRoles"
      variant="outline"
      size="sm"
      :disabled="blocked"
      @click="$emit('toggle-edit', editing === personId ? '' : personId)"
      >{{ editing === personId ? 'Rollen schließen' : 'Rollen bearbeiten' }}</Button
    >
    <Button v-if="canManageContracts" variant="outline" size="sm" as-child>
      <NuxtLink :to="'/admin/contracts?user=' + personId">Verträge</NuxtLink>
    </Button>
  </div>
</template>
