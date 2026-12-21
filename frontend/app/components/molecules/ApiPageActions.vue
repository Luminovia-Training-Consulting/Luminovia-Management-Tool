<script setup lang="ts">
import { RouterLink } from 'vue-router'
import Button from '~/components/ui/Button.vue'

defineProps<{
  mode: 'hub' | 'docs' | 'swagger'
}>()
</script>

<template>
  <Button v-if="mode !== 'hub'" variant="outline" as-child>
    <RouterLink to="/api">API &amp; Integrationen</RouterLink>
  </Button>
  <Button v-if="mode !== 'docs'" :variant="mode === 'hub' ? 'default' : 'outline'" as-child>
    <RouterLink to="/api/docs">API-Dokumentation</RouterLink>
  </Button>
  <Button v-if="mode !== 'swagger'" variant="outline" as-child>
    <RouterLink to="/api/swagger">Swagger UI</RouterLink>
  </Button>
  <Button variant="outline" as-child>
    <a href="/api/openapi.json" download>OpenAPI JSON</a>
  </Button>
</template>
