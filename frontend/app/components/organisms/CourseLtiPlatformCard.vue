<script setup lang="ts">
import KeyValue from '~/components/atoms/KeyValue.vue'
import { portalCardClass } from '~/lib/tones'

defineProps<{
  platformConfig: { issuer: string; oidcUrl: string; jwksUrl: string }
  copiedKey: string
}>()

const emit = defineEmits<{
  copy: [key: string, value: string | undefined]
}>()
</script>

<template>
  <UCard :class="portalCardClass({ accent: 'blue' })" :ui="{ body: 'grid gap-3 p-4 text-sm' }">
    <h3 class="font-display font-semibold">Plattform-Konfiguration (LTI 1.3)</h3>
    <div class="grid gap-2">
      <div class="flex flex-wrap items-center justify-between gap-2">
        <KeyValue
          label="Issuer / API-Basis"
          :value="platformConfig.issuer || '—'"
          mono
          class="min-w-0 flex-1 break-all"
        />
        <UButton
          v-if="platformConfig.issuer"
          type="button"
          size="sm"
          color="neutral"
          variant="ghost"
          :icon="copiedKey === 'issuer' ? 'i-lucide-check' : 'i-lucide-copy'"
          class="rounded-full"
          @click="emit('copy', 'issuer', platformConfig.issuer)"
        >
          {{ copiedKey === 'issuer' ? 'Kopiert' : 'Kopieren' }}
        </UButton>
      </div>
      <div class="flex flex-wrap items-center justify-between gap-2">
        <KeyValue
          label="OIDC-Autorisierungs-URL"
          :value="platformConfig.oidcUrl"
          mono
          class="min-w-0 flex-1 break-all"
        />
        <UButton
          type="button"
          size="sm"
          color="neutral"
          variant="ghost"
          :icon="copiedKey === 'oidc' ? 'i-lucide-check' : 'i-lucide-copy'"
          class="rounded-full"
          @click="emit('copy', 'oidc', platformConfig.oidcUrl)"
        >
          {{ copiedKey === 'oidc' ? 'Kopiert' : 'Kopieren' }}
        </UButton>
      </div>
      <div class="flex flex-wrap items-center justify-between gap-2">
        <KeyValue
          label="JWKS-URL"
          :value="platformConfig.jwksUrl || '—'"
          mono
          class="min-w-0 flex-1 break-all"
        />
        <UButton
          v-if="platformConfig.jwksUrl"
          type="button"
          size="sm"
          color="neutral"
          variant="ghost"
          :icon="copiedKey === 'jwks' ? 'i-lucide-check' : 'i-lucide-copy'"
          class="rounded-full"
          @click="emit('copy', 'jwks', platformConfig.jwksUrl)"
        >
          {{ copiedKey === 'jwks' ? 'Kopiert' : 'Kopieren' }}
        </UButton>
      </div>
    </div>
  </UCard>
</template>
