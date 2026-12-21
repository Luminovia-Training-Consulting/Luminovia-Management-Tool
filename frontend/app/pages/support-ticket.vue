<script setup lang="ts">
import SupportDesk from '~/components/templates/SupportDesk.vue'
definePageMeta({ path: '/support/:id' })
</script>
<template><SupportDesk :staff="false" /></template>
