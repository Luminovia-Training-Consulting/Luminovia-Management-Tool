<script setup lang="ts">
import { onMounted, ref, watch } from 'vue'
import { useHead } from '#imports'
import PageHeader from '~/components/atoms/PageHeader.vue'
import StatusNotice from '~/components/atoms/StatusNotice.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import { completeLtiAuthorize } from '~/lib/lti'

definePageMeta({ path: '/lti/authorize' })
useHead({ title: 'Lernwerkzeug wird geöffnet' })

const client = usePortal()
const { ready, session } = usePortalAuth()
const failed = ref(false)
let started = false
let capturedSearch = ''

function scrubQuery() {
  window.history.replaceState(window.history.state, '', window.location.pathname)
}

onMounted(() => {
  if (!capturedSearch) capturedSearch = window.location.search
  scrubQuery()
})

watch(
  [ready, session],
  ([isReady, currentSession]) => {
    if (!isReady || started || typeof window === 'undefined') return
    started = true
    const search = capturedSearch || window.location.search
    capturedSearch = search
    scrubQuery()
    if (!client || !currentSession) {
      failed.value = true
      return
    }
    void completeLtiAuthorize(client, currentSession, search).catch(() => {
      failed.value = true
    })
  },
  { immediate: true },
)
</script>

<template>
  <main class="mx-auto max-w-2xl space-y-4 p-4">
    <PageHeader title="Lernwerkzeug wird geöffnet" :level="1" />
    <StatusNotice v-if="failed || (ready && !session)" tone="destructive">
      Der Vorgang konnte nicht abgeschlossen werden. Prüfe Berechtigung und Konfiguration. Starte
      den Kurslink bei Bedarf erneut.
    </StatusNotice>
    <AsyncState v-else state="loading" message="Lernwerkzeug wird geöffnet …" />
  </main>
</template>
