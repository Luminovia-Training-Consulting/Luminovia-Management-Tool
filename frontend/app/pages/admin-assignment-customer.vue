<script setup lang="ts">
import { useHead } from '#imports'
import AdminAccess from '~/components/templates/AdminAccess.vue'
import CustomerVisibility from '~/components/templates/CustomerVisibility.vue'
definePageMeta({ path: '/admin/assignment-customer' })
useHead({ title: 'Kundendaten bei Aufträgen' })
</script>
<template>
  <AdminAccess v-slot="{ ctx }"><CustomerVisibility :ctx="ctx" /></AdminAccess>
</template>
