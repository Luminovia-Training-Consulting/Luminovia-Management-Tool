<script setup lang="ts">
import AdminAccess from '~/components/templates/AdminAccess.vue'
import PlatformTransfer from '~/components/templates/PlatformTransfer.vue'
definePageMeta({ path: '/admin/platform/json' })
</script>
<template>
  <AdminAccess v-slot="{ ctx }"><PlatformTransfer :key="ctx.session.user.id" :ctx="ctx" /></AdminAccess>
</template>
