<script setup lang="ts">
import { navigateTo } from '#app'
import { useInstallation } from '~/composables/useInstallation'
import Agenda from '~/components/templates/Agenda.vue'
const { capabilities } = useInstallation()
if (capabilities.value?.academy) await navigateTo('/learning', { replace: true })
</script>
<template><Agenda v-if="!capabilities?.academy" compact /></template>
