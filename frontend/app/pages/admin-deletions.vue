<script setup lang="ts">
import AdminAccess from '~/components/templates/AdminAccess.vue'
import AdminDeletions from '~/components/templates/AdminDeletions.vue'
definePageMeta({ path: '/admin/deletions' })
</script>
<template>
  <AdminAccess v-slot="{ ctx }"><AdminDeletions :ctx="ctx" /></AdminAccess>
</template>
