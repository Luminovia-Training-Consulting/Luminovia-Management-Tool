<script setup lang="ts">
import AdminAccess from '~/components/templates/AdminAccess.vue'
import AdminDirectory from '~/components/templates/AdminDirectory.vue'
definePageMeta({ path: '/admin/platform' })
</script>
<template>
  <AdminAccess v-slot="{ ctx }">
    <AdminDirectory :ctx="ctx" system-path="/admin/platform/system" />
  </AdminAccess>
</template>
