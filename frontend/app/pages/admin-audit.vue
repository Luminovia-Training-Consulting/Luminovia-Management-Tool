<script setup lang="ts">
import AdminAccess from '~/components/templates/AdminAccess.vue'
import AdminAudit from '~/components/templates/AdminAudit.vue'
definePageMeta({ path: '/admin/audit' })
</script>
<template>
  <AdminAccess v-slot="{ ctx }"><AdminAudit :ctx="ctx" /></AdminAccess>
</template>
