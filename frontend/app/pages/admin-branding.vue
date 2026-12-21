<script setup lang="ts">
import AdminAccess from '~/components/templates/AdminAccess.vue'
import AdminBranding from '~/components/templates/AdminBranding.vue'
definePageMeta({ path: '/admin/platform/branding' })
</script>
<template>
  <AdminAccess v-slot="{ ctx }"><AdminBranding :ctx="ctx" /></AdminAccess>
</template>
