<script setup lang="ts">
import { useHead } from '#imports'
import AdminAccess from '~/components/templates/AdminAccess.vue'
import AdminDeletions from '~/components/templates/AdminDeletions.vue'
definePageMeta({ path: '/admin/deletions' })
useHead({ title: 'Löschvorgänge' })
</script>
<template>
  <AdminAccess v-slot="{ ctx }"><AdminDeletions :ctx="ctx" /></AdminAccess>
</template>
