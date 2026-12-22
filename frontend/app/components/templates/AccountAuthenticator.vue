<script setup lang="ts">
import { onMounted, ref, shallowRef } from 'vue'
import { authenticatorAvailable, type SettingsContext } from '~/lib/account-settings'
import { assertCurrent, enrollAuthenticator } from '~/lib/portal-setup'
import { usePortalAuth } from '~/composables/usePortalAuth'
import AuthenticatorSetup from '~/components/molecules/AuthenticatorSetup.vue'
import Button from '~/components/ui/Button.vue'
import Card from '~/components/ui/Card.vue'
import Select from '~/components/ui/Select.vue'
import Input from '~/components/ui/Input.vue'
const { ctx } = defineProps<{ ctx: SettingsContext }>()
const { verifyOptional } = usePortalAuth()
const allowed = ref(false),
  busy = ref(false),
  message = ref(''),
  code = ref(''),
  factor = ref('')
const devices = shallowRef<{ id: string; label: string }[]>([])
const enrollment = shallowRef<Awaited<ReturnType<typeof enrollAuthenticator>>>()
onMounted(async () => {
  try {
    if (!(await authenticatorAvailable(ctx))) return
    const result = await ctx.client.auth.mfa.listFactors()
    if (result.error) throw result.error
    await assertCurrent(ctx.client, ctx.session)
    ctx.signal.throwIfAborted()
    devices.value = result.data.totp
      .filter((item) => item.status === 'verified')
      .map((item, i) => ({ id: item.id, label: item.friendly_name || 'Authenticator ' + (i + 1) }))
    factor.value = devices.value[0]?.id ?? ''
    allowed.value = true
  } catch {
    allowed.value = false
  }
})
async function run() {
  if (!allowed.value || busy.value || ctx.signal.aborted) return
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
      message.value = 'Authenticator bestätigt.'
    }
  } catch {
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
    <AuthenticatorSetup v-if="enrollment" :enrollment="enrollment" />
    <form class="grid gap-3" @submit.prevent="run">
      <label v-if="devices.length > 1" class="grid gap-1"
        >Gerät<Select v-model="factor" :disabled="busy" @change="code = ''"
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
      <Button class="justify-self-start" variant="outline" type="submit" :disabled="busy">{{
        factor ? 'Code prüfen' : 'Authenticator verbinden'
      }}</Button>
    </form>
    <p v-if="message" role="status">{{ message }}</p>
  </Card>
</template>
