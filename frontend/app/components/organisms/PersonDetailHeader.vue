<script setup lang="ts">
import type { DropdownMenuItem } from '@nuxt/ui'
import PageHeader from '~/components/atoms/PageHeader.vue'

defineProps<{
  title: string
  copiedId: boolean
  canBrowsePeople: boolean
  isSelf: boolean
  userId: string
  manageItems: DropdownMenuItem[][]
  canEditProfile: boolean
  canDeleteThisAccount: boolean
}>()

const emit = defineEmits<{
  copyId: []
  editProfile: []
  deleteAccount: []
}>()
</script>
<template>
  <PageHeader :title="title" eyebrow="Personen" accent="mint" :level="2">
    <template #actions>
      <UButton
        type="button"
        color="neutral"
        variant="outline"
        size="sm"
        :icon="copiedId ? 'i-lucide-check' : 'i-lucide-copy'"
        class="min-h-11 lg:min-h-9 rounded-full"
        @click="emit('copyId')"
      >
        {{ copiedId ? 'ID kopiert' : 'ID kopieren' }}
      </UButton>
      <UButton
        v-if="canBrowsePeople"
        to="/people"
        color="neutral"
        variant="outline"
        size="sm"
        icon="i-lucide-arrow-left"
        class="min-h-11 lg:min-h-9 rounded-full"
      >
        Zurück zu Personen
      </UButton>
      <UButton
        v-if="!isSelf"
        :to="{ path: '/chat', query: { contact: userId } }"
        color="primary"
        variant="solid"
        size="sm"
        icon="i-lucide-message-square"
        class="min-h-11 lg:min-h-9 rounded-full btn-brand-gradient text-white shadow-sm shadow-brand/25 hover:shadow-md hover:brightness-110"
      >
        Nachricht senden
      </UButton>
      <UButton
        v-if="!manageItems.length && canEditProfile"
        type="button"
        color="neutral"
        variant="outline"
        size="sm"
        icon="i-lucide-pencil"
        class="min-h-11 lg:min-h-9 rounded-full"
        @click="emit('editProfile')"
      >
        Profil bearbeiten
      </UButton>
      <UButton
        v-if="!manageItems.length && canDeleteThisAccount"
        type="button"
        color="error"
        variant="solid"
        size="sm"
        icon="i-lucide-trash-2"
        class="min-h-11 lg:min-h-9 rounded-full"
        @click="emit('deleteAccount')"
      >
        Account löschen
      </UButton>
      <UDropdownMenu
        v-if="manageItems.length"
        :items="manageItems"
        :content="{ align: 'end', sideOffset: 6 }"
      >
        <UButton
          type="button"
          color="neutral"
          variant="outline"
          size="sm"
          icon="i-lucide-more-horizontal"
          class="min-h-11 lg:min-h-9 rounded-full"
          aria-label="Verwalten"
        >
          Verwalten
        </UButton>
      </UDropdownMenu>
    </template>
  </PageHeader>
</template>
