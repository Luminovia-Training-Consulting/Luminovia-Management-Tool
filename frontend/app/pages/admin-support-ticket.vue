<script setup lang="ts">
import SupportDesk from '~/components/templates/SupportDesk.vue'
definePageMeta({ path: '/admin/platform/support/:id' })
</script>
<template><SupportDesk :staff="true" /></template>
