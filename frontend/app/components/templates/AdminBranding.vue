<script setup lang="ts">
import { ref, shallowRef } from 'vue'
import { adminFailure, type AdminContext } from '~/lib/admin'
import { type Brand, saveBrand } from '~/lib/admin-brand'
import { useRuntimeConfig } from '#app'
import { usePortalBrand } from '~/composables/usePortalBrand'
import { readPublicBrand, uploadLogo, clearLogo, type PublicLogo } from '~/lib/portal-brand'
import {
  academyPublicLinkFields,
  brandLinks,
  publishBrand,
  readIcon,
  setIcon,
  type Links,
  type Icon,
} from '~/lib/academy-brand'
import Alert from '~/components/ui/Alert.vue'
import FilePicker from '~/components/ui/FilePicker.vue'
import Card from '~/components/ui/Card.vue'
import Button from '~/components/ui/Button.vue'
import Input from '~/components/ui/Input.vue'
import PageHeader from '~/components/atoms/PageHeader.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
const props = defineProps<{ ctx: AdminContext; embedded?: boolean }>()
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
const links = shallowRef<Links>()
const urls = ref({ support_url: '', terms_url: '', legal_url: '', privacy_url: '' })
const icon = shallowRef<Icon>()
const image = shallowRef<File>()
const packageName = ref(false)
const remove = ref<'logo' | 'icon'>()
async function updateImage(key: 'logo' | 'icon', clear = false) {
  if (busy.value || (clear && remove.value !== key)) return
  busy.value = true
  message.value = ''
  try {
    if (key === 'logo' && asset.value && clear) {
      asset.value = await clearLogo(props.ctx, asset.value)
      selected.value = undefined
      await refresh(true)
    } else if (key === 'icon' && icon.value && (clear || image.value)) {
      const fallback = getComputedStyle(document.documentElement).getPropertyValue('--primary')
      const color =
        current.value?.theme_color || (/^#[0-9a-f]{6}$/i.test(fallback.trim()) ? fallback.trim() : undefined)
      if (!clear && !color) {
        message.value = 'Bitte zuerst eine Akzentfarbe speichern.'
        return
      }
      icon.value = await setIcon(props.ctx, config, icon.value, clear ? undefined : image.value, color)
      image.value = undefined
    } else return
    message.value = 'Bild aktualisiert.'
  } catch {
    message.value = 'Änderung nicht bestätigt. Bitte Dateiformat und Version prüfen.'
  } finally {
    busy.value = false
    remove.value = undefined
  }
}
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
  if (busy.value) return
  busy.value = true
  failed.value = undefined
  remove.value = undefined
  packageName.value = false
  links.value = icon.value = image.value = undefined
  current.value = asset.value = undefined
  selected.value = undefined
  confirmation.value = message.value = ''
  try {
    const snapshot = await readPublicBrand(props.ctx.client, props.ctx.signal, installation.value)
    if (props.ctx.academy) {
      const [currentLinks, currentIcon] = await Promise.all([
        brandLinks(props.ctx.client, props.ctx.signal, props.ctx.academy.installationId),
        readIcon(props.ctx),
      ])
      links.value = currentLinks
      for (const [key] of academyPublicLinkFields) urls.value[key] = currentLinks[key] ?? ''
      icon.value = currentIcon
      packageName.value = !snapshot.appearance?.name
    }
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
  } finally {
    busy.value = false
  }
}
void load()
async function save() {
  if (busy.value || current.value === undefined) return
  busy.value = true
  message.value = ''
  try {
    if (props.ctx.academy) {
      if (!links.value || confirmation.value !== (packageName.value ? 'Standard' : fields.value.name.trim()))
        throw new Error('confirmation')
      const saved = await publishBrand(
        props.ctx,
        { ...fields.value, ...urls.value },
        current.value?.version ?? 0,
        links.value,
        packageName.value,
      )
      current.value = saved.branding
      links.value = saved.links
    } else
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
  <section class="grid min-w-0 gap-4">
    <PageHeader v-if="!embedded" :level="2" accent="lilac" title="Öffentliches Erscheinungsbild" />
    <Card accent="lilac" class="grid min-w-0 max-w-2xl gap-4 rounded-2xl p-5">
      <h3 v-if="embedded" class="font-display text-xl font-semibold tracking-tight">
        Öffentliches Erscheinungsbild
      </h3>
      <AsyncState v-if="failed" :state="failed" @retry="load" />
      <AsyncState v-else-if="current === undefined" state="loading" />
      <form v-else class="grid gap-3" @submit.prevent="save">
        <p class="text-sm text-muted-foreground tabular-nums">
          Diese Angaben gelten für die gesamte Installation. Version {{ current?.version ?? 0 }}
        </p>
        <Button
          v-if="links"
          variant="outline"
          shape="pill"
          class="justify-self-start"
          :disabled="busy"
          @click="packageName = !packageName"
          >{{
            packageName ? 'Eigenen Namen verwenden' : 'Paketstandard für Name und Farbe verwenden'
          }}</Button
        >
        <template v-if="!packageName">
          <label class="grid gap-1 text-sm font-medium"
            >Name<Input v-model="fields.name" maxlength="72" required :disabled="busy"
          /></label>
          <label class="grid gap-1 text-sm font-medium"
            >Kurzname<Input v-model="fields.short_name" maxlength="20" required :disabled="busy"
          /></label>
          <label class="grid gap-1 text-sm font-medium"
            >Designfarbe (Raute und sechs Hexadezimalstellen)<Input
              v-model="fields.theme_color"
              maxlength="7"
              required
              :disabled="busy"
          /></label>
        </template>
        <template v-if="links">
          <p class="text-sm text-muted-foreground tabular-nums">
            Öffentliche Links · Version {{ links.version }}. Leere Felder entfernen den Link.
          </p>
          <label
            v-for="[key, label] in academyPublicLinkFields"
            :key="key"
            class="grid gap-1 text-sm font-medium"
            >{{ label
            }}<Input v-model="urls[key]" type="url" maxlength="500" placeholder="https://" :disabled="busy"
          /></label>
        </template>
        <label class="grid gap-1 text-sm font-medium"
          >{{
            packageName
              ? 'Paketstandard mit „Standard“ bestätigen'
              : 'Zur Bestätigung den neuen Namen wiederholen'
          }}<Input v-model="confirmation" required autocomplete="off" :disabled="busy"
        /></label>
        <Alert v-if="message" tone="info">{{ message }}</Alert>
        <div class="flex flex-wrap gap-2">
          <Button
            type="submit"
            shape="pill"
            :disabled="
              busy || !confirmation || confirmation !== (packageName ? 'Standard' : fields.name.trim())
            "
            >Änderung speichern</Button
          ><Button variant="outline" shape="pill" :disabled="busy" @click="load">Neu laden</Button>
        </div>
      </form>
      <section
        v-if="asset !== undefined && !failed"
        class="grid min-w-0 gap-3 border-t border-hairline/80 pt-4"
      >
        <h3 class="font-display font-semibold tabular-nums">Logo · Version {{ asset?.version ?? 0 }}</h3>
        <img
          v-if="asset?.png_base64"
          :src="'data:image/png;base64,' + asset.png_base64"
          alt="Aktuelles Logo"
          class="max-h-20 max-w-full object-contain"
        />
        <FilePicker label="Logo auswählen" accept="image/png" :disabled="busy" @select="selected = $event" />
        <p class="text-sm text-muted-foreground wrap-anywhere">{{ selected?.name }} PNG bis 256 KiB</p>
        <div class="flex flex-wrap gap-2">
          <Button variant="outline" shape="pill" :disabled="busy || !selected" @click="saveLogo"
            >Logo für diese Installation speichern</Button
          >
          <Button
            v-if="asset?.png_base64"
            variant="outline"
            shape="pill"
            :disabled="busy"
            @click="remove = 'logo'"
            >Paketlogo verwenden</Button
          >
        </div>
      </section>
      <section v-if="icon && !failed" class="grid min-w-0 gap-3 border-t border-hairline/80 pt-4">
        <h3 class="font-display font-semibold tabular-nums">App-Symbol · Version {{ icon.version }}</h3>
        <p class="text-sm text-muted-foreground">
          {{ icon.custom ? 'Eigenes Symbol' : 'Paketsymbol' }} · PNG, 512 × 512 Pixel, bis 1 MB
        </p>
        <FilePicker
          label="App-Symbol auswählen"
          accept="image/png"
          :disabled="busy"
          @select="image = $event"
        />
        <p v-if="image" class="text-sm wrap-anywhere">{{ image.name }}</p>
        <div class="flex flex-wrap gap-2">
          <Button variant="outline" shape="pill" :disabled="busy || !image" @click="updateImage('icon')"
            >App-Symbol veröffentlichen</Button
          >
          <Button v-if="icon.custom" variant="outline" shape="pill" :disabled="busy" @click="remove = 'icon'"
            >Paketsymbol verwenden</Button
          >
        </div>
      </section>
      <Card v-if="remove" accent="peach" surface="tinted" class="grid gap-3 rounded-2xl p-4 text-sm">
        <p>
          {{ remove === 'logo' ? 'Eigenes Logo' : 'Eigenes App-Symbol' }} entfernen und den Paketstandard
          verwenden?
        </p>
        <div class="flex flex-wrap gap-2">
          <Button variant="destructive" shape="pill" :disabled="busy" @click="updateImage(remove, true)"
            >Entfernen bestätigen</Button
          >
          <Button variant="outline" shape="pill" :disabled="busy" @click="remove = undefined"
            >Abbrechen</Button
          >
        </div>
      </Card>
    </Card>
  </section>
</template>
