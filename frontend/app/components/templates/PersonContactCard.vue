<script lang="ts">
export function contactEmailLink(value: string): string | null {
  if (value.length > 254 || value.includes('\\') || value.includes(':')) return null
  for (let i = 0; i < value.length; i++) {
    const code = value.charCodeAt(i)
    if (code < 0x20 || code === 0x7f) return null
  }
  if (!/^[^\s@<>]+@[^\s@<>]+\.[^\s@<>]+$/.test(value)) return null
  return `mailto:${encodeURIComponent(value)}`
}

export function contactPhoneLink(value: string): string | null {
  if (!/^[+0-9 ()./-]{3,50}$/.test(value)) return null
  const normalized = value.replace(/[ ()./-]/g, '')
  return /^\+?\d{3,20}$/.test(normalized) ? `tel:${normalized}` : null
}
</script>
<script setup lang="ts">
import { computed, ref, shallowRef, watch } from 'vue'
import { useToast } from '#imports'
import AsyncState from '~/components/molecules/AsyncState.vue'
import { useClipboardCopy } from '~/composables/useClipboardCopy'
import type { PeopleContext } from '~/lib/people-details'
import { scopedRpc } from '~/lib/scoped-rpc'
import { portalCardClass } from '~/lib/tones'
import { personContactSchema } from '../../../shared/settings/privacy-schema'

const props = defineProps<{ ctx: PeopleContext; userId: string }>()
const toast = useToast()
const { copiedKey, copy } = useClipboardCopy()
const loading = ref(false)
const loadError = ref(false)
const contact = shallowRef<{ email: string | null; phone: string | null }>()
let controller: AbortController | undefined

const rows = computed(() => {
  if (loadError.value || !contact.value) return []
  const list = []
  if (contact.value.email)
    list.push({
      kind: 'email' as const,
      value: contact.value.email,
      href: contactEmailLink(contact.value.email),
      label: 'E-Mail schreiben',
      icon: 'i-lucide-mail',
      copyLabel: 'E-Mail kopieren',
    })
  if (contact.value.phone)
    list.push({
      kind: 'phone' as const,
      value: contact.value.phone,
      href: contactPhoneLink(contact.value.phone),
      label: 'Anrufen',
      icon: 'i-lucide-phone',
      copyLabel: 'Telefon kopieren',
    })
  return list
})

async function load() {
  controller?.abort()
  const active = new AbortController()
  controller = active
  const onParentAbort = () => active.abort(props.ctx.signal.reason)
  if (props.ctx.signal.aborted) {
    active.abort(props.ctx.signal.reason)
    return
  }
  props.ctx.signal.addEventListener('abort', onParentAbort, { once: true })
  loading.value = true
  loadError.value = false
  contact.value = undefined
  try {
    const raw = await scopedRpc({ ...props.ctx, signal: active.signal }, 'person_contact', {
      p_user_id: props.userId,
    })
    if (active.signal.aborted) return
    contact.value = personContactSchema.parse(raw)
  } catch {
    if (!active.signal.aborted) {
      contact.value = undefined
      loadError.value = true
    }
  } finally {
    props.ctx.signal.removeEventListener('abort', onParentAbort)
    if (controller === active && !active.signal.aborted) loading.value = false
  }
}

async function copyContact(value: string, kind: 'email' | 'phone') {
  const ok = await copy(value, kind)
  toast.add({
    title: ok ? 'Kontaktangabe kopiert' : 'Kopieren nicht möglich',
    description: ok
      ? kind === 'email'
        ? 'Die E-Mail-Adresse wurde kopiert.'
        : 'Die Telefonnummer wurde kopiert.'
      : 'Bitte wähle die Kontaktangabe manuell aus.',
    color: ok ? 'success' : 'error',
  })
}

watch(
  [() => props.ctx, () => props.userId],
  (_, __, onCleanup) => {
    void load()
    onCleanup(() => controller?.abort())
  },
  { immediate: true },
)
</script>
<template>
  <UCard :class="portalCardClass({ accent: 'blue' })" aria-label="Kontakt">
    <template #header>
      <div class="flex items-center gap-2">
        <UIcon name="i-lucide-contact" class="size-4 text-primary" aria-hidden="true" />
        <h3 class="font-display font-semibold">Kontakt</h3>
      </div>
    </template>
    <AsyncState v-if="loading" state="loading" variant="inline" />
    <div v-else-if="loadError" class="grid gap-3">
      <UAlert
        color="error"
        variant="subtle"
        role="alert"
        description="Kontaktangaben konnten nicht geladen werden."
      />
      <UButton
        type="button"
        color="neutral"
        variant="outline"
        size="sm"
        icon="i-lucide-refresh-cw"
        class="justify-self-start"
        @click="load"
      >
        Erneut laden
      </UButton>
    </div>
    <p v-else-if="!rows.length" class="text-sm text-muted">
      Keine Kontaktangaben für dein Konto freigegeben.
    </p>
    <div v-else class="grid gap-3 text-sm">
      <div v-for="row in rows" :key="row.kind" class="flex flex-wrap items-center justify-between gap-2">
        <span class="min-w-0 font-medium wrap-anywhere" :class="{ 'tabular-nums': row.kind === 'phone' }">
          {{ row.value }}
        </span>
        <div class="flex flex-wrap items-center gap-2">
          <UButton
            v-if="row.href"
            as="a"
            :href="row.href"
            color="neutral"
            variant="outline"
            size="sm"
            :icon="row.icon"
          >
            {{ row.label }}
          </UButton>
          <UButton
            type="button"
            color="neutral"
            variant="ghost"
            size="sm"
            :icon="copiedKey === row.kind ? 'i-lucide-check' : 'i-lucide-copy'"
            @click="copyContact(row.value, row.kind)"
          >
            {{ copiedKey === row.kind ? 'Kopiert' : row.copyLabel }}
          </UButton>
        </div>
      </div>
    </div>
  </UCard>
</template>
