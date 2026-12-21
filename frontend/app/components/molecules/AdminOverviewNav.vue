<script setup lang="ts">
import Button from '~/components/ui/Button.vue'
defineProps<{ canCreateManagement: boolean }>()
</script>
<template>
  <nav aria-label="Akademie verwalten" class="flex flex-wrap gap-2">
    <Button as-child variant="outline"
      ><NuxtLink to="/administration/audit">Verwaltungslog</NuxtLink></Button
    >
    <template v-if="canCreateManagement">
      <Button as-child variant="outline"
        ><NuxtLink to="/administration/mail">E-Mail und Zustellung</NuxtLink></Button
      >
      <Button as-child variant="outline"><NuxtLink to="/support/access">Supportzugriff</NuxtLink></Button>
    </template>
  </nav>
</template>
