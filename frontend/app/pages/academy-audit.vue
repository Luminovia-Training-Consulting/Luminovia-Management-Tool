<script setup lang="ts">
import AcademyOperations from '~/components/templates/AcademyOperations.vue'
import AdminAudit from '~/components/templates/AdminAudit.vue'
definePageMeta({ path: '/administration/audit' })
</script>
<template>
  <AcademyOperations v-slot="{ ctx }" title="Aktivitätsprotokoll"
    ><AdminAudit :ctx="ctx"
  /></AcademyOperations>
</template>
