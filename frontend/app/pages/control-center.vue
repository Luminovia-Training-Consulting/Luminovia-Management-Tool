<script setup lang="ts">
import AdminAccess from '~/components/templates/AdminAccess.vue'
import ControlCenter from '~/components/templates/ControlCenter.vue'
</script>
<template>
  <AdminAccess v-slot="{ ctx }"><ControlCenter :ctx="ctx" /></AdminAccess>
</template>
