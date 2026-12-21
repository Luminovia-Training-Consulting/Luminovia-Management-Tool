<script setup lang="ts">
import { useHead } from '#imports'
import DeveloperApiView from '~/components/templates/DeveloperApiView.vue'

definePageMeta({ path: '/api/docs' })
useHead({ title: 'API-Dokumentation' })
</script>
<template>
  <DeveloperApiView mode="docs" />
</template>
