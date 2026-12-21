<script setup lang="ts">
import AdminAccess from '~/components/templates/AdminAccess.vue'
import AdminDirectory from '~/components/templates/AdminDirectory.vue'
definePageMeta({ path: '/admin/operations' })
</script>
<template>
  <AdminAccess v-slot="{ ctx }"><AdminDirectory :ctx="ctx" /></AdminAccess>
</template>
