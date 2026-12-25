<script setup lang="ts">
import type { Session } from '@supabase/supabase-js'
import { computed, onMounted, ref, shallowRef } from 'vue'
import { authenticatorAvailable, type SettingsContext } from '~/lib/account-settings'
import { assertCurrent, enrollAuthenticator } from '~/lib/portal-setup'
import { fromSelectValue, selectItem, type PortalSelectItem } from '~/lib/select-items'
import { portalCardClass } from '~/lib/tones'
import { usePortalAuth } from '~/composables/usePortalAuth'
import AuthenticatorSetup from '~/components/molecules/AuthenticatorSetup.vue'
const { ctx } = defineProps<{ ctx: SettingsContext }>()
const emit = defineEmits<{ 'factors-changed': [count: number] }>()
const { session: authSession, verifyOptional } = usePortalAuth()
const allowed = ref(false),
  checking = ref(true),
  busy = ref(false),
  message = ref(''),
  messageTone = ref<'success' | 'destructive'>('success'),
  code = ref(''),
  deviceName = ref(''),
  factor = ref(''),
  confirmRemove = ref('')
const devices = shallowRef<{ id: string; label: string }[]>([])
const deviceItems = computed<PortalSelectItem[]>(() =>
  devices.value.map((device) => selectItem(device.label, device.id)),
)
function currentSession(): Session {
  const live = authSession.value
  return live && live.user.id === ctx.session.user.id ? live : ctx.session
}
function currentCtx(): SettingsContext {
  const live = currentSession()
  return live === ctx.session ? ctx : { ...ctx, session: live }
}
function sanitizeDeviceName(raw: string): string {
  const trimmed = raw.trim()
  if (!trimmed) return ''
  if (trimmed.length > 64 || /\p{Cc}/u.test(trimmed)) throw new Error('invalid_device_name')
  return trimmed
}
function onFactorChange(raw: unknown) {
  factor.value = fromSelectValue(raw)
  code.value = ''
}
const enrollment = shallowRef<Awaited<ReturnType<typeof enrollAuthenticator>>>()
async function enrollWithDeviceName(expected: Session, label: string) {
  const mfa = ctx.client.auth.mfa
  const { data, error } = await mfa.listFactors()
  if (error) throw error
  const allFactors = data.all ?? data.totp
  const usedNames = new Set(
    allFactors
      .filter((item) => item.factor_type === 'totp' && item.status === 'verified' && item.friendly_name)
      .map((item) => item.friendly_name),
  )
  let friendlyName = label
  if (usedNames.has(friendlyName)) {
    let index = 2
    while (usedNames.has(`${label} ${index}`)) index++
    friendlyName = `${label} ${index}`
  }
  for (const item of data.all ?? []) {
    if (item.factor_type === 'totp' && item.status === 'unverified' && item.friendly_name === friendlyName) {
      await assertCurrent(ctx.client, expected)
      const removed = await mfa.unenroll({ factorId: item.id })
      if (removed.error) throw removed.error
    }
  }
  await assertCurrent(ctx.client, expected)
  const result = await mfa.enroll({ factorType: 'totp', issuer: 'Luminovia', friendlyName })
  if (result.error) throw result.error
  await assertCurrent(ctx.client, expected)
  return { id: result.data.id, secret: result.data.totp.secret, qr: result.data.totp.qr_code }
}
async function loadFactors(expected = currentSession()) {
  if (expected.user.id !== ctx.session.user.id) throw new Error('session')
  const result = await ctx.client.auth.mfa.listFactors()
  if (result.error) throw result.error
  await assertCurrent(ctx.client, expected)
  ctx.signal.throwIfAborted()
  devices.value = result.data.totp
    .filter((item) => item.status === 'verified')
    .map((item, i) => ({ id: item.id, label: item.friendly_name || 'Authenticator ' + (i + 1) }))
  emit('factors-changed', devices.value.length)
  if (!enrollment.value) {
    factor.value = devices.value.some((item) => item.id === factor.value)
      ? factor.value
      : (devices.value[0]?.id ?? '')
  }
}
onMounted(async () => {
  try {
    const active = currentCtx()
    if (!(await authenticatorAvailable(active))) return
    await loadFactors(active.session)
    allowed.value = true
  } catch {
    allowed.value = false
  } finally {
    checking.value = false
  }
})
async function startEnroll() {
  if (!allowed.value || !ctx.writable || busy.value || ctx.signal.aborted) return
  busy.value = true
  message.value = ''
  try {
    const active = currentCtx()
    if (!navigator.onLine || !(await authenticatorAvailable(active))) throw new Error('denied')
    const customLabel = sanitizeDeviceName(deviceName.value)
    const setup = customLabel
      ? await enrollWithDeviceName(active.session, customLabel)
      : await enrollAuthenticator(ctx.client, active.session, { allowAdditional: true })
    ctx.signal.throwIfAborted()
    enrollment.value = setup
    factor.value = setup.id
    deviceName.value = ''
  } catch (reason) {
    if (!ctx.signal.aborted) {
      messageTone.value = 'destructive'
      message.value =
        reason instanceof Error && reason.message === 'invalid_device_name'
          ? 'Bitte wähle einen gültigen Gerätenamen (max. 64 Zeichen).'
          : 'Einrichtung fehlgeschlagen. Prüfe deinen Zugriff und versuche es erneut.'
    }
  } finally {
    if (!ctx.signal.aborted) busy.value = false
  }
}
async function cancelEnroll() {
  const pending = enrollment.value
  enrollment.value = undefined
  code.value = ''
  deviceName.value = ''
  factor.value = devices.value[0]?.id ?? ''
  if (!pending || ctx.signal.aborted) return
  try {
    await ctx.client.auth.mfa.unenroll({ factorId: pending.id })
  } catch {
    /* Best-effort cleanup of unverified factor. */
  }
}
async function removeFactor(id: string) {
  if (!allowed.value || !ctx.writable || busy.value || ctx.signal.aborted || confirmRemove.value !== id)
    return
  busy.value = true
  message.value = ''
  try {
    const active = currentCtx()
    if (!navigator.onLine || !(await authenticatorAvailable(active))) throw new Error('denied')
    const result = await ctx.client.auth.mfa.unenroll({ factorId: id })
    if (result.error) throw result.error
    await loadFactors(currentSession())
    confirmRemove.value = ''
    messageTone.value = 'success'
    message.value = 'Authenticator-Gerät entfernt.'
  } catch {
    if (!ctx.signal.aborted) {
      messageTone.value = 'destructive'
      message.value = 'Entfernen fehlgeschlagen. Prüfe deinen Zugriff und versuche es erneut.'
    }
  } finally {
    if (!ctx.signal.aborted) busy.value = false
  }
}
async function run() {
  if (!allowed.value || !ctx.writable || busy.value || ctx.signal.aborted) return
  if (!factor.value) {
    await startEnroll()
    return
  }
  busy.value = true
  message.value = ''
  try {
    const active = currentCtx()
    if (!navigator.onLine || !(await authenticatorAvailable(active))) throw new Error('denied')
    await verifyOptional(active.session, factor.value, code.value)
    enrollment.value = undefined
    await loadFactors(currentSession())
    messageTone.value = 'success'
    message.value = 'Authenticator bestätigt.'
  } catch {
    if (!ctx.signal.aborted) {
      messageTone.value = 'destructive'
      message.value = 'Bestätigung fehlgeschlagen. Prüfe deinen Zugriff und den aktuellen Code.'
    }
  } finally {
    code.value = ''
    if (!ctx.signal.aborted) busy.value = false
  }
}
</script>
<template>
  <UCard v-if="allowed" :class="portalCardClass({ accent: 'mint' })" :ui="{ body: 'grid gap-3 p-5' }">
    <h2 class="font-display text-lg font-semibold tracking-tight">Zwei-Faktor-Anmeldung</h2>
    <ul v-if="devices.length" class="divide-y rounded-xl border border-hairline px-3">
      <li v-for="device in devices" :key="device.id" class="grid gap-2 py-2.5">
        <div class="flex flex-wrap items-center justify-between gap-2">
          <span class="min-w-0 text-sm font-medium wrap-anywhere">{{ device.label }}</span>
          <div class="flex flex-wrap gap-2">
            <UButton
              v-if="confirmRemove !== device.id"
              color="neutral"
              variant="outline"
              size="sm"
              :disabled="busy || !ctx.writable"
              @click="confirmRemove = device.id"
              >Entfernen</UButton
            >
            <template v-else>
              <UButton
                color="error"
                variant="solid"
                size="sm"
                :disabled="busy || !ctx.writable"
                @click="removeFactor(device.id)"
                >Entfernen bestätigen</UButton
              >
              <UButton color="neutral" variant="ghost" size="sm" :disabled="busy" @click="confirmRemove = ''"
                >Abbrechen</UButton
              >
            </template>
          </div>
        </div>
        <UAlert
          v-if="confirmRemove === device.id"
          color="warning"
          variant="subtle"
          role="alert"
          :description="
            devices.length === 1
              ? 'Hinweis: Dies ist dein letztes bestätigtes Gerät. Nach dem Entfernen fällt deine Sitzung auf AAL1 zurück und du musst bei der nächsten Anmeldung ggf. einen neuen Authenticator einrichten.'
              : 'Hinweis: Zum Entfernen eines Geräts kann eine bestätigte Sitzung (AAL2) erforderlich sein. In einer AAL1-Sitzung bestätige zuerst einen Code.'
          "
        />
      </li>
    </ul>
    <AuthenticatorSetup v-if="enrollment" :enrollment="enrollment" />
    <form class="grid gap-3" @submit.prevent="run">
      <label v-if="!enrollment && devices.length > 1" class="grid gap-1 text-sm font-medium"
        >Gerät<USelect
          :model-value="factor"
          :items="deviceItems"
          value-key="value"
          label-key="label"
          :disabled="busy"
          @update:model-value="onFactorChange"
      /></label>
      <label v-if="factor" class="grid gap-1 text-sm font-medium"
        >Sicherheitscode<UInput
          :model-value="code"
          autocomplete="one-time-code"
          inputmode="numeric"
          pattern="[0-9]{6}"
          maxlength="6"
          required
          :disabled="busy"
          @update:model-value="code = String($event ?? '')"
      /></label>
      <label v-if="!enrollment" class="grid gap-1 text-sm font-medium"
        >Gerätename (optional)<UInput
          id="totp-device-name"
          :model-value="deviceName"
          maxlength="64"
          placeholder="z. B. Arbeits-Handy"
          :disabled="busy || !ctx.writable"
          @update:model-value="deviceName = String($event ?? '')"
      /></label>
      <div class="flex flex-wrap gap-2">
        <UButton color="neutral" variant="outline" type="submit" :disabled="busy || !ctx.writable">{{
          factor ? 'Code prüfen' : 'Authenticator verbinden'
        }}</UButton>
        <UButton
          v-if="!enrollment && devices.length > 0"
          type="button"
          color="neutral"
          variant="ghost"
          :disabled="busy || !ctx.writable"
          @click="startEnroll"
        >
          Weiteres Gerät verbinden
        </UButton>
        <UButton
          v-if="enrollment"
          type="button"
          color="neutral"
          variant="ghost"
          :disabled="busy"
          @click="cancelEnroll"
        >
          Abbrechen
        </UButton>
      </div>
    </form>
    <UAlert
      v-if="message"
      :color="messageTone === 'destructive' ? 'error' : 'success'"
      variant="subtle"
      :role="messageTone === 'destructive' ? 'alert' : 'status'"
      :description="message"
    />
  </UCard>
  <UAlert
    v-else-if="checking"
    color="neutral"
    variant="subtle"
    role="status"
    description="Sicherheitsoptionen werden geladen …"
  />
  <UAlert
    v-else
    color="info"
    variant="subtle"
    role="status"
    description="Die Zwei-Faktor-Anmeldung ist für dieses Konto derzeit nicht verfügbar."
  />
</template>
