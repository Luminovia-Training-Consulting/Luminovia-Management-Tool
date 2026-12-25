<script setup lang="ts">
import { watch } from 'vue'
import { useRoute, useRouter, useRuntimeConfig } from '#imports'
import AssistanceHub from '~/components/templates/AssistanceHub.vue'
definePageMeta({ path: '/assistance' })
const route = useRoute()
const router = useRouter()
const isInternal = useRuntimeConfig().public.installationEdition === 'internal'
watch(
  () => route.query.section,
  (section) => {
    if (section !== 'api' && section !== 'support') return
    const query = { ...route.query }
    delete query.section
    const path = section === 'api' ? '/api' : isInternal ? '/support' : '/support/access'
    void router.replace({ path, query, hash: route.hash })
  },
  { immediate: true },
)
</script>
<template>
  <AssistanceHub v-if="route.query.section !== 'api' && route.query.section !== 'support'" />
</template>
