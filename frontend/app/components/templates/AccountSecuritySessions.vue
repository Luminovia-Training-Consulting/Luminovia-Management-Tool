<script setup lang="ts">
import { useRuntimeConfig } from '#imports'
import { computed, onMounted, onScopeDispose, ref, shallowRef } from 'vue'
import { abortSignalAny } from '~/lib/abort-signal'
import type { SettingsContext } from '~/lib/account-settings'
import {
  ComplianceApiError,
  formatSessionLabel,
  isValidPasskeyLabel,
  isWebAuthnSupported,
  listAuthSessions,
  listWebAuthnCredentials,
  performWebAuthnRegistration,
  revokeAuthSession,
  revokeWebAuthnCredential,
  WEBAUTHN_LABEL_MAX_CHARS,
  type AuthSessionSummary,
  type ComplianceApiOptions,
  type WebAuthnCredentialSummary,
} from '~/lib/compliance-security'
import { formatDateTimeDe } from '~/lib/format-cache'
import { portalCardClass } from '~/lib/tones'

const props = defineProps<{ ctx: SettingsContext }>()
const config = useRuntimeConfig().public
const controller = new AbortController()
onScopeDispose(() => controller.abort())

const sessions = shallowRef<AuthSessionSummary[]>([])
const credentials = shallowRef<WebAuthnCredentialSummary[]>([])
const sessionsLoading = ref(false),
  sessionsBusy = ref(false),
  sessionsCurrentOnly = ref(false),
  sessionsNotice = ref(''),
  sessionsError = ref('')
const webAuthnSupported = ref(isWebAuthnSupported()),
  passkeysLoading = ref(false),
  passkeysBusy = ref(false),
  passkeysAvailable = ref(true),
  passkeyLabel = ref(''),
  passkeysNotice = ref(''),
  passkeysError = ref('')

const isCurrent = (item: AuthSessionSummary) => Boolean(item.current || item.is_current)
const otherSessionsCount = computed(() => sessions.value.filter((item) => !isCurrent(item)).length)
const canAddPasskey = computed(
  () =>
    webAuthnSupported.value &&
    passkeysAvailable.value &&
    !passkeysBusy.value &&
    isValidPasskeyLabel(passkeyLabel.value),
)
const apiOptions = (): ComplianceApiOptions & { signal: AbortSignal } => ({
  baseUrl: String(config.supabaseUrl ?? ''),
  accessToken: props.ctx.session.access_token,
  apikey: String(config.supabasePublishableKey ?? '') || undefined,
  signal: abortSignalAny([controller.signal, props.ctx.signal]),
})
const isUnavailable = (cause: unknown) =>
  cause instanceof ComplianceApiError && [404, 501, 503].includes(cause.status)
const errorText = (cause: unknown, fallback: string) =>
  cause instanceof ComplianceApiError ? cause.message : fallback
function formatSessionTime(item: AuthSessionSummary): string | null {
  const raw = item.refreshed_at || item.updated_at || item.created_at
  return raw ? formatDateTimeDe(raw) : null
}

async function runBusy(
  flag: { value: boolean },
  noticeRef: { value: string } | undefined,
  errorRef: { value: string },
  task: (opts: ComplianceApiOptions & { signal: AbortSignal }) => Promise<void>,
  fallback: string,
  onError?: (cause: unknown) => boolean,
) {
  const opts = apiOptions()
  if (flag.value || opts.signal.aborted) return
  flag.value = true
  if (noticeRef) noticeRef.value = ''
  errorRef.value = ''
  try {
    await task(opts)
  } catch (cause) {
    if (!opts.signal.aborted && !onError?.(cause)) errorRef.value = errorText(cause, fallback)
  } finally {
    if (!opts.signal.aborted) flag.value = false
  }
}

const loadSessions = () =>
  runBusy(
    sessionsLoading,
    undefined,
    sessionsError,
    async (opts) => {
      const result = await listAuthSessions(opts)
      if (opts.signal.aborted) return
      sessions.value = result.sessions
      sessionsCurrentOnly.value = result.current_only
    },
    'Aktive Sitzungen konnten nicht geladen werden.',
    (cause) => {
      if (!isUnavailable(cause)) return false
      sessionsError.value = 'Die Sitzungsübersicht ist derzeit nicht verfügbar.'
      return true
    },
  )

const endSession = (session: AuthSessionSummary) => {
  if (isCurrent(session)) return
  void runBusy(
    sessionsBusy,
    sessionsNotice,
    sessionsError,
    async (opts) => {
      await revokeAuthSession(opts, { session_id: session.id })
      if (opts.signal.aborted) return
      sessionsNotice.value = `Sitzung „${formatSessionLabel(session)}“ wurde beendet.`
      await loadSessions()
    },
    'Die Sitzung konnte nicht beendet werden.',
  )
}

const endOtherSessions = () =>
  runBusy(
    sessionsBusy,
    sessionsNotice,
    sessionsError,
    async (opts) => {
      const result = await revokeAuthSession(opts, { revoke_others: true })
      if (opts.signal.aborted) return
      sessionsCurrentOnly.value = result.current_only === true || result.mode === 'current_only'
      const revokedCount =
        typeof result.db_revoked_count === 'number'
          ? result.db_revoked_count
          : typeof result.revoked === 'number'
            ? result.revoked
            : undefined
      sessionsNotice.value =
        revokedCount !== undefined
          ? `${revokedCount} weitere Sitzung(en) wurden abgemeldet.`
          : 'Alle anderen Sitzungen wurden abgemeldet.'
      await loadSessions()
    },
    'Andere Sitzungen konnten nicht abgemeldet werden.',
  )

const loadPasskeys = () =>
  runBusy(
    passkeysLoading,
    undefined,
    passkeysError,
    async (opts) => {
      const result = await listWebAuthnCredentials(opts)
      if (opts.signal.aborted) return
      credentials.value = result.credentials
      passkeysAvailable.value = result.available !== false
    },
    'Registrierte Passkeys konnten nicht geladen werden.',
    (cause) => {
      if (!isUnavailable(cause)) return false
      passkeysAvailable.value = false
      passkeysError.value = 'Passkey-Verwaltung ist auf diesem Server derzeit nicht aktiviert.'
      return true
    },
  )

const addPasskey = () => {
  if (!canAddPasskey.value) return
  const label = passkeyLabel.value.trim()
  void runBusy(
    passkeysBusy,
    passkeysNotice,
    passkeysError,
    async (opts) => {
      await performWebAuthnRegistration(opts, label)
      if (opts.signal.aborted) return
      passkeyLabel.value = ''
      passkeysNotice.value = `Passkey „${label}“ wurde hinzugefügt.`
      await loadPasskeys()
    },
    'Passkey konnte nicht registriert werden.',
    (cause) => {
      const name = cause instanceof Error ? cause.name : ''
      if (name === 'NotAllowedError' || name === 'AbortError') {
        passkeysError.value = 'Passkey-Erstellung wurde abgebrochen oder nicht freigegeben.'
        return true
      }
      if (isUnavailable(cause)) {
        passkeysAvailable.value = false
        passkeysError.value = 'Passkey-Registrierung ist auf diesem Server derzeit nicht verfügbar.'
        return true
      }
      return false
    },
  )
}

const removePasskey = (cred: WebAuthnCredentialSummary) =>
  runBusy(
    passkeysBusy,
    passkeysNotice,
    passkeysError,
    async (opts) => {
      await revokeWebAuthnCredential(opts, cred.id)
      if (opts.signal.aborted) return
      passkeysNotice.value = `Passkey „${cred.label}“ wurde entfernt.`
      await loadPasskeys()
    },
    'Passkey konnte nicht entfernt werden.',
  )

onMounted(() => {
  webAuthnSupported.value = isWebAuthnSupported()
  void loadSessions()
  void loadPasskeys()
})
</script>

<template>
  <div class="grid min-w-0 gap-5">
    <UCard :class="portalCardClass({ accent: 'blue' })" :ui="{ body: 'grid min-w-0 gap-4' }">
      <div class="flex flex-wrap items-center justify-between gap-2">
        <div class="flex items-center gap-2">
          <UIcon name="i-lucide-laptop" class="size-4 text-tone" aria-hidden="true" />
          <h3 class="font-display text-lg font-semibold tracking-tight">Aktive Sitzungen</h3>
        </div>
        <div class="flex flex-wrap gap-2">
          <UButton
            v-if="!sessionsCurrentOnly && otherSessionsCount > 0"
            color="neutral"
            variant="outline"
            size="sm"
            icon="i-lucide-log-out"
            :disabled="sessionsBusy || sessionsLoading"
            @click="endOtherSessions"
            >Alle anderen Sitzungen abmelden</UButton
          >
          <UButton
            color="neutral"
            variant="ghost"
            size="sm"
            icon="i-lucide-refresh-cw"
            :loading="sessionsLoading"
            :disabled="sessionsBusy"
            @click="loadSessions"
            >Aktualisieren</UButton
          >
        </div>
      </div>

      <UAlert
        v-if="sessionsCurrentOnly"
        color="info"
        variant="subtle"
        role="status"
        description="Der Server zeigt derzeit nur deine aktuelle Sitzung an."
      />
      <UAlert
        v-if="sessionsNotice"
        color="success"
        variant="subtle"
        role="status"
        :description="sessionsNotice"
      />
      <UAlert v-if="sessionsError" color="error" variant="subtle" role="alert" :description="sessionsError" />

      <USkeleton v-if="sessionsLoading && !sessions.length" class="h-14 w-full rounded-xl" />
      <p v-else-if="!sessions.length" class="text-sm text-muted">Keine aktiven Sitzungen gefunden.</p>
      <ul v-else class="divide-y divide-hairline rounded-xl border border-hairline">
        <li
          v-for="item in sessions"
          :key="item.id"
          class="flex flex-wrap items-center justify-between gap-2 p-3 text-sm"
        >
          <div class="grid min-w-0 gap-1">
            <div class="flex flex-wrap items-center gap-2">
              <span class="font-medium wrap-anywhere">{{ formatSessionLabel(item) }}</span>
              <UBadge v-if="isCurrent(item)" color="success" variant="subtle">Aktuelle Sitzung</UBadge>
              <UBadge v-if="item.aal" color="neutral" variant="outline">{{ item.aal.toUpperCase() }}</UBadge>
            </div>
            <p class="text-xs text-muted tabular-nums">
              <span v-if="formatSessionTime(item)">Aktivität: {{ formatSessionTime(item) }}</span>
              <span v-if="item.ip"> · IP: {{ item.ip }}</span>
            </p>
          </div>
          <UButton
            v-if="!isCurrent(item)"
            color="neutral"
            variant="ghost"
            size="sm"
            class="rounded-full text-danger hover:bg-danger/10 hover:text-danger"
            :disabled="sessionsBusy"
            @click="endSession(item)"
            >Beenden</UButton
          >
        </li>
      </ul>
    </UCard>

    <UCard :class="portalCardClass({ accent: 'lilac' })" :ui="{ body: 'grid min-w-0 gap-4' }">
      <div class="flex flex-wrap items-center justify-between gap-2">
        <div class="flex items-center gap-2">
          <UIcon name="i-lucide-key-round" class="size-4 text-tone" aria-hidden="true" />
          <h3 class="font-display text-lg font-semibold tracking-tight">Passkeys (WebAuthn)</h3>
        </div>
        <UButton
          color="neutral"
          variant="ghost"
          size="sm"
          icon="i-lucide-refresh-cw"
          :loading="passkeysLoading"
          :disabled="passkeysBusy"
          @click="loadPasskeys"
          >Aktualisieren</UButton
        >
      </div>

      <UAlert
        v-if="!webAuthnSupported"
        color="info"
        variant="subtle"
        role="status"
        description="Dieser Browser unterstützt keine Passkeys (WebAuthn / PublicKeyCredential)."
      />
      <UAlert
        v-if="passkeysNotice"
        color="success"
        variant="subtle"
        role="status"
        :description="passkeysNotice"
      />
      <UAlert v-if="passkeysError" color="error" variant="subtle" role="alert" :description="passkeysError" />

      <form
        v-if="webAuthnSupported && passkeysAvailable"
        class="flex flex-wrap items-end gap-2 rounded-xl border border-hairline bg-surface-muted/30 p-3"
        @submit.prevent="addPasskey"
      >
        <UFormField label="Bezeichnung für neuen Passkey" class="min-w-52 flex-1">
          <UInput
            v-model="passkeyLabel"
            :maxlength="WEBAUTHN_LABEL_MAX_CHARS"
            placeholder="z. B. Arbeits-Laptop"
            class="w-full"
            :disabled="passkeysBusy"
          />
        </UFormField>
        <UButton
          type="submit"
          color="primary"
          icon="i-lucide-plus"
          :loading="passkeysBusy"
          :disabled="!canAddPasskey"
          >Passkey hinzufügen</UButton
        >
      </form>

      <USkeleton v-if="passkeysLoading && !credentials.length" class="h-12 w-full rounded-xl" />
      <p v-else-if="!credentials.length" class="text-sm text-muted">Keine Passkeys registriert.</p>
      <ul v-else class="divide-y divide-hairline rounded-xl border border-hairline">
        <li
          v-for="cred in credentials"
          :key="cred.id || cred.credential_id"
          class="flex flex-wrap items-center justify-between gap-2 p-3 text-sm"
        >
          <div class="grid min-w-0 gap-1">
            <div class="flex flex-wrap items-center gap-2">
              <span class="font-medium wrap-anywhere">{{ cred.label }}</span>
              <UBadge v-if="cred.backup_eligible" color="neutral" variant="soft">Synchronisiert</UBadge>
            </div>
            <p class="text-xs text-muted tabular-nums">
              Erstellt: {{ formatDateTimeDe(cred.created_at) }}
              <span v-if="cred.last_used_at"> · Zuletzt: {{ formatDateTimeDe(cred.last_used_at) }}</span>
            </p>
          </div>
          <UButton
            color="neutral"
            variant="ghost"
            size="sm"
            class="rounded-full text-danger hover:bg-danger/10 hover:text-danger"
            :disabled="passkeysBusy"
            @click="removePasskey(cred)"
            >Entfernen</UButton
          >
        </li>
      </ul>
    </UCard>
  </div>
</template>
