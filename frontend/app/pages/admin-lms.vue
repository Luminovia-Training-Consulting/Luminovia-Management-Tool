<script setup lang="ts">
import AdminAccess from '~/components/templates/AdminAccess.vue'
import AdminLms from '~/components/templates/AdminLms.vue'
definePageMeta({ path: '/admin/platform/lms' })
</script>
<template>
  <AdminAccess v-slot="{ ctx }"><AdminLms :ctx="ctx" /></AdminAccess>
</template>
