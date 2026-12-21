<script setup lang="ts">
import { useHead } from '#imports'
import AdminLecturerBlocks from '~/components/templates/AdminLecturerBlocks.vue'

definePageMeta({ path: '/admin/lecturer-blocks' })
useHead({ title: 'Dozentensperren' })
</script>
<template>
  <AdminLecturerBlocks />
</template>
