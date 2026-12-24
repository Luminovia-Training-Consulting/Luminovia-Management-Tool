<script setup lang="ts">
import { computed, onScopeDispose, ref, watch } from 'vue'
import { accessDenied, type RequestContext } from '~/lib/scoped-rpc'
import { takeover, type TakeoverKind } from '~/lib/takeover'
import { portalCardClass } from '~/lib/tones'

const props = withDefaults(
  defineProps<{
    ctx: RequestContext
    kind: TakeoverKind
    id: string
    autoLoad?: boolean
    silentDenied?: boolean
  }>(),
  {
    autoLoad: true,
    silentDenied: false,
  },
)

const emit = defineEmits<{ saved: [exempt: boolean] }>()

const copy = computed(() =>
  props.kind === 'lecturer'
    ? {
        heading: 'Direkte Kursbuchung (Lebenslauf & Vertrag ignorieren)',
        activeBadge: 'Direktbuchung aktiv',
        inactiveBadge: 'Standardprüfung',
        explanation:
          'Wenn aktiviert, kann diese Person sofort normal Kurse buchen — Lebenslauf- und Rahmenvertrag-Anforderungen werden ignoriert. Unternehmenssperren und Terminüberschneidungen werden weiterhin strikt geprüft.',
        checkboxLabel: 'Lebenslauf & Vertrag ignorieren — Kursbuchung direkt freischalten',
        enabledNotice:
          'Einstellung gespeichert. Die Person kann ab sofort Kurse direkt buchen (außer bei Unternehmenssperren oder Terminüberschneidungen).',
        disabledNotice: 'Ausnahme deaktiviert. Lebenslauf und Rahmenvertrag werden wieder geprüft.',
      }
    : {
        heading: 'Ausnahme zur Dokumentenprüfung',
        activeBadge: 'Ausnahme aktiv',
        inactiveBadge: 'Standardprüfung',
        explanation:
          'Wenn aktiviert, entfällt die Dokumentenprüfung für die Zuweisung bei diesem Unternehmen. Termine und Zugriffsrechte werden weiterhin geprüft.',
        checkboxLabel: 'Dokumentenprüfung für dieses Unternehmen ignorieren',
        enabledNotice:
          'Einstellung gespeichert. Die Dokumentenprüfung für dieses Unternehmen wird ab sofort ignoriert (Termine und Zugriffsrechte werden weiterhin geprüft).',
        disabledNotice:
          'Ausnahme deaktiviert. Die Dokumentenprüfung für dieses Unternehmen ist wieder aktiv.',
      },
)

const loading = ref(false)
const busy = ref(false)
const current = ref<boolean>()
const notice = ref('')
const error = ref('')
const hidden = ref(false)

const visible = computed(
  () => !hidden.value && !(props.silentDenied && loading.value && current.value === undefined),
)

let activeController: AbortController | undefined
let requestSeq = 0

function isDeniedOrNotFound(reason: unknown): boolean {
  if (accessDenied(reason)) {
    return !(reason instanceof Error && reason.message === 'session_changed')
  }
  if (typeof reason === 'object' && reason !== null) {
    if ('code' in reason && ['P0002', 'PGRST116'].includes(String(reason.code))) return true
    if ('status' in reason && reason.status === 404) return true
    if ('message' in reason && typeof reason.message === 'string') {
      const message = reason.message.toLowerCase()
      if (message.includes('not found') || message.includes('denied')) return true
    }
  }
  return false
}

function isStale(reason: unknown): boolean {
  if (reason instanceof Error && reason.message === 'changed') return true
  return (
    typeof reason === 'object' &&
    reason !== null &&
    'code' in reason &&
    ['40001', 'PT409'].includes(String(reason.code))
  )
}

function nextRequest() {
  activeController?.abort()
  const controller = new AbortController()
  activeController = controller
  const seq = ++requestSeq
  const reqCtx: RequestContext = {
    ...props.ctx,
    signal: AbortSignal.any([controller.signal, props.ctx.signal]),
  }
  return { seq, controller, reqCtx }
}

onScopeDispose(() => {
  activeController?.abort()
  activeController = undefined
})

async function load() {
  if (busy.value) return
  const { seq, controller, reqCtx } = nextRequest()
  loading.value = true
  error.value = ''
  notice.value = ''
  hidden.value = false
  try {
    const value = await takeover(reqCtx, props.kind, props.id)
    if (controller.signal.aborted || reqCtx.signal.aborted || seq !== requestSeq) return
    current.value = value
  } catch (reason) {
    if (controller.signal.aborted || reqCtx.signal.aborted || seq !== requestSeq) return
    current.value = undefined
    if (props.silentDenied && isDeniedOrNotFound(reason)) {
      hidden.value = true
      return
    }
    error.value = 'Der Status konnte nicht geladen werden. Bitte Berechtigung und aktuellen Stand prüfen.'
  } finally {
    if (seq === requestSeq) loading.value = false
  }
}

async function toggle(next: boolean) {
  if (busy.value || loading.value || current.value === undefined || next === current.value) return
  const expected = current.value
  const { seq, controller, reqCtx } = nextRequest()
  busy.value = true
  error.value = ''
  notice.value = ''
  try {
    const saved = await takeover(reqCtx, props.kind, props.id, expected)
    if (controller.signal.aborted || reqCtx.signal.aborted || seq !== requestSeq) return
    current.value = saved
    notice.value = saved ? copy.value.enabledNotice : copy.value.disabledNotice
    emit('saved', saved)
  } catch (reason) {
    if (controller.signal.aborted || reqCtx.signal.aborted || seq !== requestSeq) return
    current.value = undefined
    error.value = isStale(reason)
      ? 'Die Einstellung wurde zwischenzeitlich geändert. Bitte Status neu laden und erneut versuchen.'
      : 'Die Einstellung konnte nicht gespeichert werden. Bitte Berechtigung und aktuellen Stand prüfen.'
  } finally {
    if (seq === requestSeq) busy.value = false
  }
}

watch(
  [() => props.kind, () => props.id, () => props.autoLoad],
  () => {
    activeController?.abort()
    activeController = undefined
    requestSeq++
    loading.value = false
    busy.value = false
    current.value = undefined
    notice.value = ''
    error.value = ''
    hidden.value = false
    if (props.autoLoad) void load()
  },
  { immediate: true },
)
</script>
<template>
  <UCard
    v-if="visible"
    :class="portalCardClass({ accent: 'yellow' })"
    :ui="{ body: 'grid gap-3 p-4 text-sm' }"
  >
    <div class="flex flex-wrap items-start justify-between gap-2">
      <div class="flex min-w-0 items-center gap-2">
        <UIcon name="i-lucide-shield-check" class="size-4 shrink-0 text-primary" aria-hidden="true" />
        <h3 class="font-display font-semibold text-foreground">{{ copy.heading }}</h3>
      </div>
      <UBadge
        v-if="current !== undefined"
        :color="current ? 'success' : 'neutral'"
        :variant="current ? 'subtle' : 'soft'"
      >
        {{ current ? copy.activeBadge : copy.inactiveBadge }}
      </UBadge>
    </div>

    <p class="leading-relaxed text-muted-foreground">
      {{ copy.explanation }}
    </p>

    <div
      v-if="loading && current === undefined"
      class="flex items-center gap-2 text-muted-foreground"
      role="status"
    >
      <UIcon name="i-lucide-loader-circle" class="size-4 shrink-0 animate-spin" aria-hidden="true" />
      <span>Status wird geladen…</span>
    </div>

    <div v-else-if="current !== undefined" class="flex flex-wrap items-center gap-2">
      <UCheckbox :model-value="current" :disabled="busy" @update:model-value="toggle($event === true)">
        <template #label>
          <span class="font-medium text-foreground">{{ copy.checkboxLabel }}</span>
        </template>
      </UCheckbox>
      <UIcon
        v-if="busy"
        name="i-lucide-loader-circle"
        class="size-4 shrink-0 animate-spin text-muted-foreground"
        aria-hidden="true"
      />
    </div>

    <div v-else-if="!error">
      <UButton
        type="button"
        color="neutral"
        variant="outline"
        size="sm"
        class="rounded-full"
        :disabled="busy || loading"
        @click="load()"
        >Status laden</UButton
      >
    </div>

    <UAlert v-if="notice" color="success" variant="subtle" role="status" :title="notice" />

    <UAlert v-if="error" color="error" variant="subtle" role="alert" orientation="vertical" :title="error">
      <template #actions>
        <UButton
          type="button"
          color="neutral"
          variant="outline"
          size="sm"
          class="rounded-full text-foreground"
          :disabled="busy || loading"
          @click="load()"
        >
          Status neu laden
        </UButton>
      </template>
    </UAlert>
  </UCard>
</template>
