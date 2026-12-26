<script setup lang="ts">
import { useRoute, useRouter, useRuntimeConfig } from '#app'
import { computed, onScopeDispose, ref, shallowRef, watch } from 'vue'
import { verifyCertificateToken, type CertificateVerifyResult } from '~/lib/finance-engine'

const route = useRoute()
const router = useRouter()
const config = useRuntimeConfig().public

const tokenInput = ref('')
const loading = ref(false)
const result = shallowRef<CertificateVerifyResult | null>(null)
const errorState = ref<{ status: number; message: string } | null>(null)
const checkedOnce = ref(false)

let activeController: AbortController | undefined
onScopeDispose(() => activeController?.abort())

const routeToken = computed(() => {
  const rawParam: unknown = 'token' in route.params ? route.params.token : undefined
  const param = Array.isArray(rawParam) ? rawParam[0] : rawParam
  if (typeof param === 'string' && param.trim()) return param.trim()
  const rawQuery = route.query.token
  const query = Array.isArray(rawQuery) ? rawQuery[0] : rawQuery
  return typeof query === 'string' && query.trim() ? query.trim() : ''
})

function formatGermanDate(iso: string | null): string {
  if (!iso) return 'Unbegrenzt gültig'
  const match = /^(\d{4})-(\d{2})-(\d{2})$/.exec(iso.trim())
  return match ? `${match[3]}.${match[2]}.${match[1]}` : iso
}

async function runVerification(token: string) {
  activeController?.abort()
  const trimmed = token.trim()
  result.value = null
  errorState.value = null
  checkedOnce.value = true
  if (!trimmed) {
    errorState.value = { status: 400, message: 'Bitte gib einen Prüfcode ein.' }
    return
  }
  const controller = new AbortController()
  activeController = controller
  loading.value = true
  try {
    const response = await verifyCertificateToken({
      baseUrl: config.supabaseUrl,
      token: trimmed,
      apikey: config.supabasePublishableKey || undefined,
      signal: controller.signal,
    })
    if (controller.signal.aborted) return
    if (response.ok) result.value = response.data
    else errorState.value = { status: response.status, message: response.message }
  } catch {
    if (!controller.signal.aborted) {
      errorState.value = {
        status: 0,
        message: 'Die Zertifikatsprüfung ist derzeit nicht erreichbar.',
      }
    }
  } finally {
    if (activeController === controller) {
      activeController = undefined
      loading.value = false
    }
  }
}

function submitToken() {
  const trimmed = tokenInput.value.trim()
  if (!trimmed || trimmed === routeToken.value) {
    void runVerification(trimmed)
    return
  }
  void router.replace(`/verify/${encodeURIComponent(trimmed)}`)
}
watch(
  routeToken,
  (next) => {
    tokenInput.value = next
    if (next) return void runVerification(next)
    activeController?.abort()
    loading.value = checkedOnce.value = false
    result.value = errorState.value = null
  },
  { immediate: true },
)
const detailRows = computed(() =>
  result.value
    ? [
        { label: 'Zertifikats-ID', value: result.value.certificate_id, cls: 'font-mono font-medium' },
        { label: 'Inhaber/in', value: result.value.holder_name, cls: 'font-medium' },
        { label: 'Ausgestellt von', value: result.value.issuer_name, cls: 'font-medium' },
        { label: 'Ausstellungsdatum', value: formatGermanDate(result.value.issued_on), cls: 'tabular-nums' },
        { label: 'Gültig bis', value: formatGermanDate(result.value.expires_on), cls: 'tabular-nums' },
      ]
    : [],
)
</script>

<template>
  <main class="flex min-h-dvh items-center justify-center bg-canvas px-4 py-10">
    <div class="w-full max-w-2xl space-y-6">
      <header class="space-y-2 text-center">
        <div
          class="mx-auto flex size-12 items-center justify-center rounded-2xl border border-hairline bg-card text-primary"
        >
          <UIcon name="i-lucide-shield-check" class="size-6" />
        </div>
        <h1 class="font-display text-2xl font-semibold tracking-tight text-default">Zertifikatsprüfung</h1>
        <p class="text-sm text-muted">
          Prüfe die Echtheit und Gültigkeit eines von Luminovia ausgestellten Teilnahmezertifikats.
        </p>
      </header>

      <UCard class="rounded-2xl border border-hairline bg-card">
        <form class="space-y-4" @submit.prevent="submitToken">
          <UFormField label="Prüfcode (aus PDF oder QR-Link)" name="verify-token">
            <div class="flex flex-col gap-2 sm:flex-row">
              <UInput
                v-model="tokenInput"
                class="min-w-0 flex-1 font-mono text-xs"
                placeholder="lv1...."
                autocomplete="off"
                spellcheck="false"
                :disabled="loading"
              />
              <UButton
                type="submit"
                color="primary"
                variant="solid"
                icon="i-lucide-search-check"
                class="rounded-full"
                :loading="loading"
              >
                Prüfen
              </UButton>
            </div>
          </UFormField>
        </form>
      </UCard>

      <UCard v-if="loading" class="rounded-2xl border border-hairline bg-card" role="status" aria-busy="true">
        <div class="space-y-3">
          <USkeleton class="h-5 w-40" />
          <USkeleton class="h-4 w-full" />
          <USkeleton class="h-4 w-3/4" />
        </div>
      </UCard>

      <UCard
        v-else-if="result"
        class="rounded-2xl border border-hairline bg-card"
        :ui="{ body: 'space-y-4' }"
      >
        <UAlert
          v-if="result.valid && result.status === 'valid'"
          color="success"
          variant="soft"
          icon="i-lucide-badge-check"
          role="status"
          title="Zertifikat gültig und kryptografisch bestätigt"
          description="Die Signatur stimmt überein und das Zertifikat ist nicht abgelaufen."
        />
        <UAlert
          v-else-if="result.status === 'expired'"
          color="warning"
          variant="soft"
          icon="i-lucide-clock-alert"
          role="status"
          title="Zertifikat abgelaufen"
          description="Die Signatur ist authentisch, die Gültigkeitsdauer ist jedoch überschritten."
        />
        <UAlert
          v-else
          color="error"
          variant="soft"
          icon="i-lucide-shield-x"
          role="alert"
          title="Zertifikat nicht gültig"
        />

        <div class="flex flex-wrap items-center justify-between gap-2">
          <span class="font-display text-base font-semibold tracking-tight text-default">
            {{ result.course_title }}
          </span>
          <UBadge :color="result.status === 'valid' && result.valid ? 'success' : 'warning'" variant="soft">
            {{ result.status === 'valid' && result.valid ? 'Gültig' : 'Abgelaufen' }}
          </UBadge>
        </div>

        <dl class="divide-y divide-hairline/70 text-sm">
          <div v-for="row in detailRows" :key="row.label" class="flex flex-wrap justify-between gap-2 py-2">
            <dt class="text-muted">{{ row.label }}</dt>
            <dd :class="['text-default', row.cls]">{{ row.value }}</dd>
          </div>
        </dl>
      </UCard>

      <UAlert
        v-else-if="checkedOnce && errorState"
        color="error"
        variant="soft"
        icon="i-lucide-shield-alert"
        role="alert"
        :title="errorState.status === 404 ? 'Prüfcode ungültig' : 'Prüfung fehlgeschlagen'"
        :description="errorState.message"
      />
    </div>
  </main>
</template>
