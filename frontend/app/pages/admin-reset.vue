<script setup lang="ts">
import AsyncState from '~/components/molecules/AsyncState.vue'
definePageMeta({ path: '/admin/reset', alias: ['/reset'] })
</script>
<template>
  <AsyncState state="denied" message="Das Zurücksetzen der Installation ist im Portal nicht verfügbar." />
</template>
