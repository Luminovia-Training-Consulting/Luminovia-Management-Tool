<script setup lang="ts">
import { computed, onMounted, ref, shallowRef, watch } from 'vue'
import { useHead } from '#imports'
import PageHeader from '~/components/atoms/PageHeader.vue'
import StatusNotice from '~/components/atoms/StatusNotice.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import Button from '~/components/ui/Button.vue'
import LtiSelectionCard from '~/components/organisms/LtiSelectionCard.vue'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import { isUuid, ltiSessionBoundary, reviewLtiSelection, type LtiSelection } from '~/lib/lti'

definePageMeta({ path: '/lti/selection' })
useHead({ title: 'Gewähltes Lernmaterial prüfen' })

const failedMessage =
  'Der Vorgang konnte nicht abgeschlossen werden. Prüfe Berechtigung und Konfiguration. Starte den Kurslink bei Bedarf erneut.'

const client = usePortal()
const { ready, session } = usePortalAuth()
const id = ref('')
const mounted = ref(false)
const selection = shallowRef<LtiSelection | null>(null)
const state = ref<'loading' | 'ready' | 'invalid' | 'unavailable'>('loading')
const retry = ref(0)
const publishing = ref(false)
const published = ref(false)
const publishError = ref('')
let activeBoundary: string | null = null

const boundary = computed(() => ltiSessionBoundary(session.value?.access_token))

onMounted(() => {
  id.value = window.location.hash.slice(1)
  window.history.replaceState(window.history.state, '', window.location.pathname)
  mounted.value = true
  if (!isUuid(id.value)) {
    state.value = 'invalid'
  }
})

watch(boundary, (nextBoundary) => {
  if (activeBoundary !== nextBoundary) {
    activeBoundary = nextBoundary
    published.value = false
    publishError.value = ''
  }
})

watch(
  [mounted, id, ready, () => session.value?.user.id, boundary, retry],
  (_, __, cleanup) => {
    let aborted = false
    cleanup(() => {
      aborted = true
    })
    selection.value = null
    if (!mounted.value) {
      state.value = 'loading'
      return
    }
    if (!isUuid(id.value)) {
      state.value = 'invalid'
      return
    }
    if (!ready.value) {
      state.value = 'loading'
      return
    }
    if (!client || !session.value) {
      state.value = 'invalid'
      return
    }
    state.value = 'loading'
    void reviewLtiSelection(client, id.value, 'read')
      .then((data) => {
        if (aborted) return
        selection.value = data
        state.value = 'ready'
      })
      .catch(() => {
        if (!aborted) state.value = 'unavailable'
      })
  },
  { immediate: true },
)

async function publishSelection() {
  if (!client || !session.value || !isUuid(id.value) || publishing.value || published.value) return
  const expectedBoundary = boundary.value
  publishing.value = true
  publishError.value = ''
  try {
    await reviewLtiSelection(client, id.value, 'publish')
    if (boundary.value !== expectedBoundary) return
    published.value = true
    retry.value++
  } catch {
    if (boundary.value === expectedBoundary) publishError.value = failedMessage
  } finally {
    publishing.value = false
  }
}
</script>

<template>
  <main class="mx-auto max-w-2xl space-y-4 p-4">
    <PageHeader title="Gewähltes Lernmaterial prüfen" :level="1" />
    <StatusNotice v-if="state === 'invalid'" tone="destructive">
      {{ failedMessage }}
    </StatusNotice>
    <AsyncState v-else-if="state === 'loading'" state="loading" />
    <AsyncState
      v-else-if="state === 'unavailable'"
      state="unavailable"
      message="Die Auswahl konnte nicht geladen werden."
      @retry="retry++"
    />
    <LtiSelectionCard
      v-else-if="selection"
      :selection="selection"
      :busy="publishing"
      :published="published"
      :error="publishError"
      @publish="publishSelection"
    >
      <template #footer>
        <Button variant="outline" as-child>
          <NuxtLink :to="`/courses?run=${encodeURIComponent(selection.run_id)}&view=course&section=lti`">
            Zurück zu den Kurswerkzeugen
          </NuxtLink>
        </Button>
      </template>
    </LtiSelectionCard>
  </main>
</template>
