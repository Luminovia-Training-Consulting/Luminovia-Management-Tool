<script setup lang="ts">
import FinanceReportsWorkspace from '~/components/templates/FinanceReportsWorkspace.vue'
// Route params distinguish report changes. Aliases alone compare as the same Vue Router location.
definePageMeta({
  path: '/:workspace(admin|client)?/finance/:section(accounting|analytics|exports|incoming)?/:detail(learning)?',
})
</script>
<template>
  <FinanceReportsWorkspace />
</template>
