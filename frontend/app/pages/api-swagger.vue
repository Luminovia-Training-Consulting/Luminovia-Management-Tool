<script setup lang="ts">
import { useHead } from '#imports'
import DeveloperApiView from '~/components/templates/DeveloperApiView.vue'

definePageMeta({ path: '/api/swagger' })
useHead({ title: 'Swagger UI' })
</script>
<template>
  <DeveloperApiView mode="swagger" />
</template>
