<script setup lang="ts">
import AdminAccess from '~/components/templates/AdminAccess.vue'
import CustomerVisibility from '~/components/templates/CustomerVisibility.vue'
definePageMeta({ path: '/admin/assignment-customer' })
</script>
<template>
  <AdminAccess v-slot="{ ctx }"><CustomerVisibility :ctx="ctx" /></AdminAccess>
</template>
