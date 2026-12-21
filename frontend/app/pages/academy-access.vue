<script setup lang="ts">
import AcademyOperations from '~/components/templates/AcademyOperations.vue'
import AcademyAccess from '~/components/templates/AcademyAccess.vue'
definePageMeta({ path: '/support/access' })
</script>
<template>
  <AcademyOperations v-slot="{ ctx }" title="Befristeter Supportzugriff"
    ><AcademyAccess :ctx="ctx"
  /></AcademyOperations>
</template>
