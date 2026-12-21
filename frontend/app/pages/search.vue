<script setup lang="ts">
import { navigateTo, useRoute } from '#app'
import GlobalSearchWorkspace from '~/components/templates/GlobalSearchWorkspace.vue'

const route = useRoute()
if (Object.keys(route.query).length || route.hash) await navigateTo('/search', { replace: true })
</script>

<template>
  <GlobalSearchWorkspace />
</template>
