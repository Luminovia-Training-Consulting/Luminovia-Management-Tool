<script setup lang="ts">
import { ref, shallowRef } from 'vue'
import { adminFailure, type AdminContext } from '~/lib/admin'
import { type Brand, saveBrand } from '~/lib/admin-brand'
import { useRuntimeConfig } from '#app'
import { usePortalBrand } from '~/composables/usePortalBrand'
import { readPublicBrand, uploadLogo, type PublicLogo } from '~/lib/portal-brand'
import FilePicker from '~/components/ui/FilePicker.vue'
import Card from '~/components/ui/Card.vue'
import Button from '~/components/ui/Button.vue'
import Input from '~/components/ui/Input.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
const props = defineProps<{ ctx: AdminContext }>()
const current = shallowRef<Brand | null>()
const fields = ref({ name: '', short_name: '', theme_color: '' })
const confirmation = ref('')
const failed = ref<'unavailable' | 'denied'>()
const message = ref('')
const busy = ref(false)
const { refresh, installation } = usePortalBrand()
const asset = shallowRef<PublicLogo | null>()
const selected = shallowRef<File>()
const config = useRuntimeConfig().public
async function saveLogo() {
  if (!selected.value || busy.value || asset.value === undefined) return
  busy.value = true
  message.value = ''
  try {
    asset.value = await uploadLogo(
      props.ctx,
      config,
      asset.value?.version ?? 0,
      installation.value ?? current.value?.installation_id ?? asset.value?.installation_id,
      selected.value,
    )
    selected.value = undefined
    await refresh(true)
    message.value = 'Logo gespeichert.'
  } catch {
    message.value = 'Logo nicht bestätigt. Bitte prüfe Format, Größe und aktuelle Version.'
  } finally {
    busy.value = false
  }
}
async function load() {
  failed.value = undefined
  current.value = asset.value = undefined
  selected.value = undefined
  confirmation.value = message.value = ''
  try {
    const snapshot = await readPublicBrand(props.ctx.client, props.ctx.signal, installation.value)
    const result = snapshot.appearance
    asset.value = snapshot.asset
    current.value = result
    fields.value = {
      name: result?.name ?? '',
      short_name: result?.short_name ?? '',
      theme_color: result?.theme_color ?? '',
    }
  } catch (cause) {
    failed.value = adminFailure(cause)
  }
}
void load()
async function save() {
  if (busy.value || current.value === undefined) return
  busy.value = true
  message.value = ''
  try {
    current.value = await saveBrand(
      props.ctx,
      current.value,
      fields.value,
      confirmation.value,
      installation.value,
    )
    await refresh(true)
    message.value = 'Erscheinungsbild gespeichert.'
  } catch {
    message.value = 'Nicht bestätigt. Prüfe die Eingaben und lade bei Konflikten den aktuellen Stand.'
  } finally {
    confirmation.value = ''
    busy.value = false
  }
}
</script>
<template>
  <Card class="grid min-w-0 max-w-2xl gap-4 p-5">
    <h2 class="text-xl font-semibold">Öffentliches Erscheinungsbild</h2>
    <AsyncState v-if="failed" :state="failed" @retry="load" />
    <AsyncState v-else-if="current === undefined" state="loading" />
    <form v-else class="grid gap-3" @submit.prevent="save">
      <p>Diese Angaben gelten für die gesamte Installation. Version {{ current?.version ?? 0 }}</p>
      <label>Name<Input v-model="fields.name" maxlength="72" required :disabled="busy" /></label>
      <label>Kurzname<Input v-model="fields.short_name" maxlength="20" required :disabled="busy" /></label>
      <label
        >Designfarbe (Raute und sechs Hexadezimalstellen)<Input
          v-model="fields.theme_color"
          maxlength="7"
          required
          :disabled="busy"
      /></label>
      <label
        >Zur Bestätigung den neuen Namen wiederholen<Input
          v-model="confirmation"
          required
          autocomplete="off"
          :disabled="busy"
      /></label>
      <p v-if="message" role="status">{{ message }}</p>
      <div class="flex flex-wrap gap-2">
        <Button type="submit" :disabled="busy || !confirmation || confirmation !== fields.name.trim()"
          >Änderung speichern</Button
        ><Button variant="outline" :disabled="busy" @click="load">Neu laden</Button>
      </div>
    </form>
    <section v-if="asset !== undefined && !failed" class="grid min-w-0 gap-3 border-t pt-4">
      <h3 class="font-semibold">Logo · Version {{ asset?.version ?? 0 }}</h3>
      <img
        v-if="asset?.png_base64"
        :src="'data:image/png;base64,' + asset.png_base64"
        alt="Aktuelles Logo"
        class="max-h-20 max-w-full object-contain"
      />
      <FilePicker label="Logo auswählen" accept="image/png" :disabled="busy" @select="selected = $event" />
      <p class="text-sm wrap-anywhere">{{ selected?.name }} PNG bis 256 KiB</p>
      <Button variant="outline" :disabled="busy || !selected" @click="saveLogo"
        >Logo für diese Installation speichern</Button
      >
    </section>
  </Card>
</template>
