<script setup lang="ts">
import type { NuxtError } from '#app'
import { clearError, useHead } from '#imports'
import de from '@nuxt/ui/runtime/locale/de.js'
import { computed, defineAsyncComponent } from 'vue'

const PortalErrorCard = defineAsyncComponent({
  loader: () => import('~/components/organisms/PortalErrorCard.vue'),
  suspensible: false,
})

const props = defineProps<{ error: NuxtError }>()
const statusCode = computed(() => Number(props.error?.statusCode) || 500)
const title = computed(() =>
  statusCode.value === 404
    ? 'Seite nicht gefunden'
    : statusCode.value === 403
      ? 'Kein Zugriff'
      : 'Ein Fehler ist aufgetreten',
)
useHead(() => ({ title: `${statusCode.value} · ${title.value}` }))

function goHome() {
  void clearError({ redirect: '/' })
}
function goLogin() {
  void clearError({ redirect: '/login' })
}
</script>

<template>
  <UApp :locale="de">
    <PortalErrorCard :status-code="statusCode" @home="goHome" @login="goLogin" />
  </UApp>
</template>
