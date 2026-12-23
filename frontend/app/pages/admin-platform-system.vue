<script setup lang="ts">
import { defineAsyncComponent } from 'vue'
const AdminPlatformSystem = defineAsyncComponent(
  () => import('~/components/templates/AdminPlatformSystem.vue'),
)
definePageMeta({ path: '/admin/platform/system' })
</script>
<template>
  <AdminPlatformSystem />
</template>
