<script setup lang="ts">
import HelpCatalog from '~/components/templates/HelpCatalog.vue'
import { usePortalAuth } from '~/composables/usePortalAuth'

const { authenticated } = usePortalAuth()
</script>
<template>
  <HelpCatalog base-path="/help" :embedded="authenticated" />
</template>
