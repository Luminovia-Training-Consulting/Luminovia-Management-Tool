<script setup lang="ts">
import { useHead } from '#imports'
import LtiSelectionWorkspace from '~/components/templates/LtiSelectionWorkspace.vue'

definePageMeta({ path: '/lti/selection' })
useHead({ title: 'Gewähltes Lernmaterial prüfen' })
</script>

<template>
  <LtiSelectionWorkspace />
</template>
