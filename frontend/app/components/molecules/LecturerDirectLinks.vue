<script setup lang="ts">
import { MessageSquare, UserRound } from 'lucide-vue-next'
import Button from '~/components/ui/Button.vue'

defineProps<{ lecturerId: string }>()
</script>

<template>
  <div class="flex flex-wrap gap-2">
    <Button as-child size="sm" variant="secondary">
      <NuxtLink :to="{ path: '/chat', query: { contact: lecturerId } }">
        <MessageSquare class="size-4" aria-hidden="true" />
        Dozent:in anschreiben
      </NuxtLink>
    </Button>
    <Button as-child size="sm" variant="ghost">
      <NuxtLink :to="'/people/' + encodeURIComponent(lecturerId)">
        <UserRound class="size-4" aria-hidden="true" />
        Profil &amp; Lebenslauf
      </NuxtLink>
    </Button>
  </div>
</template>
