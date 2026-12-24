<script setup lang="ts">
import { onMounted, ref, shallowRef } from 'vue'
import { authenticatorAvailable, type SettingsContext } from '~/lib/account-settings'
import { assertCurrent, enrollAuthenticator } from '~/lib/portal-setup'
import { usePortalAuth } from '~/composables/usePortalAuth'
import AuthenticatorSetup from '~/components/molecules/AuthenticatorSetup.vue'
import Alert from '~/components/ui/Alert.vue'
import Button from '~/components/ui/Button.vue'
import Card from '~/components/ui/Card.vue'
import Select from '~/components/ui/Select.vue'
import Input from '~/components/ui/Input.vue'
const { ctx } = defineProps<{ ctx: SettingsContext }>()
const { verifyOptional } = usePortalAuth()
const allowed = ref(false),
  busy = ref(false),
  message = ref(''),
  messageTone = ref<'success' | 'destructive'>('success'),
  code = ref(''),
  factor = ref(''),
  confirmRemove = ref('')
const devices = shallowRef<{ id: string; label: string }[]>([])
const enrollment = shallowRef<Awaited<ReturnType<typeof enrollAuthenticator>>>()
async function loadFactors() {
  const result = await ctx.client.auth.mfa.listFactors()
  if (result.error) throw result.error
  await assertCurrent(ctx.client, ctx.session)
  ctx.signal.throwIfAborted()
  devices.value = result.data.totp
    .filter((item) => item.status === 'verified')
    .map((item, i) => ({ id: item.id, label: item.friendly_name || 'Authenticator ' + (i + 1) }))
  if (!enrollment.value) {
    factor.value = devices.value.some((item) => item.id === factor.value)
      ? factor.value
      : (devices.value[0]?.id ?? '')
  }
}
onMounted(async () => {
  try {
    if (!(await authenticatorAvailable(ctx))) return
    await loadFactors()
    allowed.value = true
  } catch {
    allowed.value = false
  }
})
async function removeFactor(id: string) {
  if (!allowed.value || !ctx.writable || busy.value || ctx.signal.aborted || confirmRemove.value !== id)
    return
  busy.value = true
  message.value = ''
  try {
    if (!navigator.onLine || !(await authenticatorAvailable(ctx))) throw new Error('denied')
    const result = await ctx.client.auth.mfa.unenroll({ factorId: id })
    if (result.error) throw result.error
    await loadFactors()
    confirmRemove.value = ''
    messageTone.value = 'success'
    message.value = 'Authenticator-Gerät entfernt.'
  } catch {
    messageTone.value = 'destructive'
    message.value = 'Entfernen fehlgeschlagen. Prüfe deinen Zugriff und versuche es erneut.'
  } finally {
    busy.value = false
  }
}
async function run() {
  if (!allowed.value || !ctx.writable || busy.value || ctx.signal.aborted) return
  busy.value = true
  message.value = ''
  try {
    if (!navigator.onLine || !(await authenticatorAvailable(ctx))) throw new Error('denied')
    if (!factor.value) {
      const setup = await enrollAuthenticator(ctx.client, ctx.session)
      ctx.signal.throwIfAborted()
      enrollment.value = setup
      factor.value = setup.id
    } else {
      await verifyOptional(ctx.session, factor.value, code.value)
      enrollment.value = undefined
      await loadFactors()
      messageTone.value = 'success'
      message.value = 'Authenticator bestätigt.'
    }
  } catch {
    messageTone.value = 'destructive'
    message.value = 'Bestätigung fehlgeschlagen. Prüfe deinen Zugriff und den aktuellen Code.'
  } finally {
    code.value = ''
    busy.value = false
  }
}
</script>
<template>
  <Card v-if="allowed" accent="mint" class="grid gap-3 rounded-2xl p-5">
    <h2 class="font-display text-lg font-semibold tracking-tight">Zwei-Faktor-Anmeldung</h2>
    <ul v-if="devices.length" class="divide-y rounded-xl border border-hairline px-3">
      <li
        v-for="device in devices"
        :key="device.id"
        class="flex flex-wrap items-center justify-between gap-2 py-2.5"
      >
        <span class="min-w-0 text-sm font-medium wrap-anywhere">{{ device.label }}</span>
        <div class="flex flex-wrap gap-2">
          <Button
            v-if="confirmRemove !== device.id"
            variant="outline"
            size="sm"
            :disabled="busy || !ctx.writable"
            @click="confirmRemove = device.id"
            >Entfernen</Button
          >
          <template v-else>
            <Button
              variant="destructive"
              size="sm"
              :disabled="busy || !ctx.writable"
              @click="removeFactor(device.id)"
              >Entfernen bestätigen</Button
            >
            <Button variant="ghost" size="sm" :disabled="busy" @click="confirmRemove = ''">Abbrechen</Button>
          </template>
        </div>
      </li>
    </ul>
    <AuthenticatorSetup v-if="enrollment" :enrollment="enrollment" />
    <form class="grid gap-3" @submit.prevent="run">
      <label v-if="devices.length > 1" class="grid gap-1"
        >Gerät<Select v-model="factor" :disabled="busy" @update:model-value="code = ''"
          ><option v-for="device in devices" :key="device.id" :value="device.id">
            {{ device.label }}
          </option></Select
        ></label
      >
      <label v-if="factor" class="grid gap-1"
        >Sicherheitscode<Input
          v-model="code"
          autocomplete="one-time-code"
          inputmode="numeric"
          pattern="[0-9]{6}"
          maxlength="6"
          required
          :disabled="busy"
      /></label>
      <Button class="justify-self-start" variant="outline" type="submit" :disabled="busy || !ctx.writable">{{
        factor ? 'Code prüfen' : 'Authenticator verbinden'
      }}</Button>
    </form>
    <Alert v-if="message" :tone="messageTone">{{ message }}</Alert>
  </Card>
</template>
