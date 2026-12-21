<script setup lang="ts">
import { onMounted, onUnmounted, shallowRef } from 'vue'
import { useRuntimeConfig } from '#imports'
import { usePortal } from '~/composables/usePortal'
import type { Links } from '~/lib/academy-brand'
import { academyPublicLinkFields } from '../../../shared/branding/academy-brand-links-schema'
const config = useRuntimeConfig().public
const client = usePortal()
const links = shallowRef<Links>()
const controller = new AbortController()
onMounted(async () => {
  if (!client || !config.installationId || config.installationEdition === 'internal') return
  try {
    const { brandLinks } = await import('~/lib/academy-brand')
    links.value = await brandLinks(client, controller.signal, config.installationId)
  } catch {
    links.value = undefined
  }
})
onUnmounted(() => controller.abort())
</script>
<template>
  <footer v-if="links" class="flex flex-wrap justify-center gap-4 text-sm">
    <template v-for="[key, label] in academyPublicLinkFields" :key="key">
      <a
        v-if="links[key]"
        class="underline underline-offset-4"
        :href="links[key]"
        target="_blank"
        rel="noopener noreferrer"
        >{{ label }}</a
      >
    </template>
  </footer>
</template>
