<script setup lang="ts">
import { navigateTo } from '#app'
import { useInstallation } from '~/composables/useInstallation'
import PortalOverview from '~/components/templates/PortalOverview.vue'
const { capabilities } = useInstallation()
if (capabilities.value?.academy) await navigateTo('/learning', { replace: true })
</script>
<template><PortalOverview v-if="capabilities && !capabilities.academy" /></template>
