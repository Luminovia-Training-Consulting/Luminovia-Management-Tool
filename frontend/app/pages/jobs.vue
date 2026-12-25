<script setup lang="ts">
import { watch } from 'vue'
import { useRoute, useRouter } from '#imports'
import JobsBoard from '~/components/templates/JobsBoard.vue'

const route = useRoute()
const router = useRouter()
watch(
  [() => route.query.substitution, () => route.hash],
  ([sub, hash]) => {
    const wantsReplacements =
      (typeof sub === 'string' && sub.trim().length > 0) ||
      hash === '#replacements' ||
      hash === '#substitutions'
    if (wantsReplacements && route.query.view !== 'replacements') {
      void router.replace({ query: { ...route.query, view: 'replacements' }, hash })
    }
  },
  { immediate: true },
)
</script>
<template>
  <JobsBoard />
</template>
