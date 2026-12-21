<script setup lang="ts">
import AdminAccess from '~/components/templates/AdminAccess.vue'
import AdminMail from '~/components/templates/AdminMail.vue'
definePageMeta({ path: '/admin/mail' })
</script>
<template>
  <AdminAccess v-slot="{ ctx }"><AdminMail :ctx="ctx" /></AdminAccess>
</template>
