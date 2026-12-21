<script setup lang="ts">
import AdminAccess from '~/components/templates/AdminAccess.vue'
import TopicCatalogue from '~/components/templates/TopicCatalogue.vue'
</script>
<template>
  <AdminAccess v-slot="{ ctx }"><TopicCatalogue :ctx="ctx" /></AdminAccess>
</template>
