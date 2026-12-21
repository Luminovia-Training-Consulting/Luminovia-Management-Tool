<script setup lang="ts">
import AdminAccess from '~/components/templates/AdminAccess.vue'
import AdminCustomer from '~/components/templates/AdminCustomer.vue'
definePageMeta({ path: '/admin/white-label' })
</script>
<template>
  <AdminAccess v-slot="{ ctx }"><AdminCustomer :ctx="ctx" /></AdminAccess>
</template>
