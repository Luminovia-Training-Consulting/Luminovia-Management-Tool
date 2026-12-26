<script setup lang="ts">
import { defineAsyncComponent } from 'vue'

const CertificateVerifyWorkspace = defineAsyncComponent(
  () => import('~/components/templates/CertificateVerifyWorkspace.vue'),
)
</script>
<template>
  <CertificateVerifyWorkspace />
</template>
