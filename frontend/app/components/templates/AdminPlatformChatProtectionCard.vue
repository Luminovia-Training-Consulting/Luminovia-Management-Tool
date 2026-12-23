<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, shallowRef } from 'vue'
import { RefreshCw, ShieldCheck, ShieldOff } from 'lucide-vue-next'
import type { AdminContext } from '~/lib/admin'
import {
  governanceErrorMessage,
  governanceFailure,
  readGlobalChatProtection,
  saveGlobalChatProtection,
  type ChatProtectionState,
} from '~/lib/platform-governance'
import Alert from '~/components/ui/Alert.vue'
import Badge from '~/components/ui/Badge.vue'
import Button from '~/components/ui/Button.vue'
import Card from '~/components/ui/Card.vue'
import Dialog from '~/components/ui/Dialog.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'

const props = withDefaults(defineProps<{ ctx: AdminContext; writable?: boolean }>(), {
  writable: true,
})

const state = shallowRef<ChatProtectionState>()
const loadError = ref<'denied' | 'unavailable'>()
const loading = ref(false)
const saving = ref(false)
const confirmOpen = ref(false)
const feedback = shallowRef<{ tone: 'success' | 'destructive'; text: string; stale?: boolean } | null>(null)

let controller: AbortController | undefined
onBeforeUnmount(() => controller?.abort())

const globalEnabled = computed(() => state.value?.global?.enabled ?? false)
const globalVersion = computed(() => state.value?.global?.version ?? 0)
const nextEnabled = computed(() => !globalEnabled.value)

const canToggle = computed(
  () => props.writable && !loading.value && !saving.value && !!state.value?.global && state.value.can_write,
)

async function load() {
  if (loading.value || saving.value || props.ctx.signal.aborted) return
  controller?.abort()
  const current = new AbortController()
  controller = current
  loading.value = true
  loadError.value = undefined
  feedback.value = null
  try {
    const result = await readGlobalChatProtection(props.ctx, current.signal)
    if (current.signal.aborted || props.ctx.signal.aborted) return
    state.value = result
  } catch (cause) {
    if (current.signal.aborted || props.ctx.signal.aborted) return
    const kind = governanceFailure(cause)
    loadError.value = kind === 'denied' ? 'denied' : 'unavailable'
  } finally {
    if (!current.signal.aborted && !props.ctx.signal.aborted) loading.value = false
  }
}

async function applyToggle() {
  if (!canToggle.value || !state.value?.global || props.ctx.signal.aborted) return
  const targetEnabled = nextEnabled.value
  const expectedVersion = globalVersion.value
  controller?.abort()
  const current = new AbortController()
  controller = current
  saving.value = true
  feedback.value = null
  try {
    const updated = await saveGlobalChatProtection(
      props.ctx,
      { enabled: targetEnabled, expectedVersion },
      current.signal,
    )
    if (current.signal.aborted || props.ctx.signal.aborted) return
    state.value = updated
    confirmOpen.value = false
    feedback.value = {
      tone: 'success',
      text: targetEnabled
        ? 'Globaler Kurschat-Schutz wurde aktiviert.'
        : 'Globaler Kurschat-Schutz wurde deaktiviert.',
    }
  } catch (cause) {
    if (current.signal.aborted || props.ctx.signal.aborted) return
    const kind = governanceFailure(cause)
    confirmOpen.value = false
    if (kind === 'denied') {
      state.value = undefined
      loadError.value = 'denied'
      return
    }
    feedback.value = {
      tone: 'destructive',
      text: governanceErrorMessage(kind, 'chat-protection'),
      stale: kind === 'conflict',
    }
  } finally {
    if (!current.signal.aborted && !props.ctx.signal.aborted) saving.value = false
  }
}

onMounted(() => {
  void load()
})
</script>

<template>
  <Card accent="mint" class="grid min-w-0 gap-4 rounded-2xl p-5">
    <header class="flex min-w-0 flex-wrap items-start justify-between gap-3">
      <div class="flex min-w-0 items-start gap-3">
        <span class="grid size-10 shrink-0 place-items-center rounded-xl bg-tone/15 text-tone">
          <ShieldCheck v-if="globalEnabled" class="size-5" aria-hidden="true" />
          <ShieldOff v-else class="size-5" aria-hidden="true" />
        </span>
        <div class="grid min-w-0 gap-0.5">
          <h3 class="font-display text-lg leading-tight font-semibold tracking-tight wrap-anywhere">
            Globaler Kurschat-Schutz
          </h3>
          <p class="text-sm text-muted-foreground wrap-anywhere">
            Erzwingt die Schutzrichtlinie für alle Kurschats plattformweit und übersteuert
            unternehmensspezifische Ausnahmen.
          </p>
        </div>
      </div>
      <div v-if="state?.global" class="flex flex-wrap items-center gap-2">
        <Badge :variant="globalEnabled ? 'success' : 'neutral'">
          {{ globalEnabled ? 'Aktiv (global erzwungen)' : 'Inaktiv' }}
        </Badge>
        <Badge variant="neutral" class="tabular-nums">Version {{ globalVersion }}</Badge>
      </div>
    </header>

    <AsyncState v-if="loadError" :state="loadError" @retry="load" />
    <AsyncState v-else-if="!state" state="loading" />
    <Alert v-else-if="!state.global" tone="info">
      Der globale Kurschat-Schutz kann nur von Plattform-Administrator:innen verwaltet werden.
    </Alert>
    <template v-else>
      <p class="text-sm text-muted-foreground">
        {{
          globalEnabled
            ? 'Der Schutz ist aktuell für alle Organisationen verbindlich aktiv. Einzelne Unternehmen können ihn nicht abschalten.'
            : 'Aktuell ist kein globaler Zwang aktiv. Unternehmen verwalten den Kurschat-Schutz jeweils selbst.'
        }}
      </p>

      <Alert v-if="feedback" :tone="feedback.tone">
        <div class="flex flex-wrap items-center justify-between gap-2">
          <span>{{ feedback.text }}</span>
          <Button v-if="feedback.stale" size="sm" variant="outline" shape="pill" @click="load">
            <RefreshCw class="size-3.5" aria-hidden="true" />
            Neu laden
          </Button>
        </div>
      </Alert>

      <div class="flex flex-wrap items-center gap-2">
        <Button
          type="button"
          shape="pill"
          :variant="globalEnabled ? 'outline' : 'default'"
          :disabled="!canToggle"
          @click="confirmOpen = true"
        >
          <ShieldOff v-if="globalEnabled" class="size-4" aria-hidden="true" />
          <ShieldCheck v-else class="size-4" aria-hidden="true" />
          {{ globalEnabled ? 'Globalen Schutz deaktivieren' : 'Globalen Schutz aktivieren' }}
        </Button>
        <Button type="button" variant="ghost" shape="pill" :disabled="loading || saving" @click="load">
          <RefreshCw class="size-4" aria-hidden="true" />
          Neu laden
        </Button>
      </div>
    </template>

    <Dialog
      :open="confirmOpen"
      :title="nextEnabled ? 'Globalen Kurschat-Schutz aktivieren?' : 'Globalen Kurschat-Schutz deaktivieren?'"
      :description="
        nextEnabled
          ? 'Der Schutz wird sofort für alle Kurschats der gesamten Plattform erzwungen.'
          : 'Unternehmen können den Schutz wieder eigenständig aktivieren oder deaktivieren.'
      "
      @update:open="!saving && (confirmOpen = $event)"
    >
      <Alert :tone="nextEnabled ? 'info' : 'warning'">
        {{
          nextEnabled
            ? 'Diese Einstellung gilt global und überschreibt bestehende Unternehmensvorgaben.'
            : 'Ohne globalen Schutz gelten wieder die jeweiligen Einstellungen der einzelnen Unternehmen.'
        }}
      </Alert>
      <template #footer>
        <div class="flex flex-wrap justify-end gap-2">
          <Button variant="outline" shape="pill" :disabled="saving" @click="confirmOpen = false">
            Abbrechen
          </Button>
          <Button shape="pill" :disabled="saving || !canToggle" @click="applyToggle">
            {{ saving ? 'Wird gespeichert…' : 'Änderung bestätigen' }}
          </Button>
        </div>
      </template>
    </Dialog>
  </Card>
</template>
