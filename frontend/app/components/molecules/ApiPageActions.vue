<script setup lang="ts">
defineProps<{
  mode: 'hub' | 'docs' | 'swagger'
}>()
</script>

<template>
  <UButton v-if="mode !== 'hub'" to="/api" color="neutral" variant="outline" class="rounded-full">
    API &amp; Integrationen
  </UButton>
  <UButton
    v-if="mode !== 'docs'"
    to="/api/docs"
    :color="mode === 'hub' ? 'primary' : 'neutral'"
    :variant="mode === 'hub' ? 'solid' : 'outline'"
    :class="[
      'rounded-full',
      mode === 'hub' &&
        'bg-linear-110 from-brand to-brand-deep text-white shadow-sm shadow-brand/25 hover:shadow-md hover:brightness-110',
    ]"
  >
    API-Dokumentation
  </UButton>
  <UButton v-if="mode !== 'swagger'" to="/api/swagger" color="neutral" variant="outline" class="rounded-full">
    Swagger UI
  </UButton>
  <UButton href="/api/openapi.json" external download color="neutral" variant="outline" class="rounded-full">
    OpenAPI JSON
  </UButton>
</template>
