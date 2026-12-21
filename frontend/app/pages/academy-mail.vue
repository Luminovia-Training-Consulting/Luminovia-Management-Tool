<script setup lang="ts">
import AcademyOperations from '~/components/templates/AcademyOperations.vue'
import AdminMail from '~/components/templates/AdminMail.vue'
definePageMeta({ path: '/administration/mail' })
</script>
<template>
  <AcademyOperations v-slot="{ ctx }" title="E-Mail-Verwaltung"><AdminMail :ctx="ctx" /></AcademyOperations>
</template>
