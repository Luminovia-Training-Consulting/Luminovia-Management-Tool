<script setup lang="ts">
import { useHead } from '#imports'
import DeveloperApiView from '~/components/templates/DeveloperApiView.vue'

definePageMeta({ path: '/api' })
useHead({ title: 'API & Integrationen' })
</script>
<template>
  <DeveloperApiView mode="hub" />
</template>
