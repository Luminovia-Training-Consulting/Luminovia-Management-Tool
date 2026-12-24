<script setup lang="ts">
import { computed, onBeforeUnmount, ref, shallowRef, watch } from 'vue'
import { adminFailure, brandColorPresets, type AdminContext } from '~/lib/admin'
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
import { portalCardClass } from '~/lib/tones'
import PortalFilePicker from '~/components/atoms/PortalFilePicker.vue'
import PageHeader from '~/components/atoms/PageHeader.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
const props = defineProps<{ ctx: AdminContext; embedded?: boolean }>()
const current = shallowRef<Brand | null>()
const fields = ref({ name: '', short_name: '', theme_color: '' })
const confirmation = ref('')
const failed = ref<'unavailable' | 'denied'>()
const message = ref('')
const messageTone = ref<'success' | 'destructive' | 'info'>('info')
const busy = ref(false)
const { refresh, installation } = usePortalBrand()
const asset = shallowRef<PublicLogo | null>()
const selected = shallowRef<File>()
const logoPreviewUrl = ref('')
const config = useRuntimeConfig().public
const links = shallowRef<Links>()
const urls = ref({ support_url: '', terms_url: '', legal_url: '', privacy_url: '' })
const icon = shallowRef<Icon>()
const image = shallowRef<File>()
const iconPreviewUrl = ref('')
const packageName = ref(false)
const remove = ref<'logo' | 'icon'>()
const copiedUrlKey = ref('')
let copiedUrlTimer: ReturnType<typeof setTimeout> | undefined

watch(selected, (file) => {
  if (logoPreviewUrl.value) URL.revokeObjectURL(logoPreviewUrl.value)
  logoPreviewUrl.value = file ? URL.createObjectURL(file) : ''
})
watch(image, (file) => {
  if (iconPreviewUrl.value) URL.revokeObjectURL(iconPreviewUrl.value)
  iconPreviewUrl.value = file ? URL.createObjectURL(file) : ''
})

onBeforeUnmount(() => {
  clearTimeout(copiedUrlTimer)
  if (logoPreviewUrl.value) URL.revokeObjectURL(logoPreviewUrl.value)
  if (iconPreviewUrl.value) URL.revokeObjectURL(iconPreviewUrl.value)
})

const iconThumbnailUrl = computed(() => (icon.value ? `/icons/icon-192.png?v=${icon.value.version}` : ''))

function safePublicUrl(raw: string): string {
  const trimmed = raw.trim()
  if (!trimmed) return ''
  try {
    const parsed = new URL(trimmed)
    return parsed.protocol === 'https:' || parsed.protocol === 'http:' ? parsed.href : ''
  } catch {
    return ''
  }
}

async function copyPublicUrl(key: string, value: string) {
  const url = safePublicUrl(value)
  if (!url) return
  try {
    await navigator.clipboard.writeText(url)
    copiedUrlKey.value = key
    clearTimeout(copiedUrlTimer)
    copiedUrlTimer = setTimeout(() => {
      if (copiedUrlKey.value === key) copiedUrlKey.value = ''
    }, 2000)
  } catch {
    copiedUrlKey.value = ''
  }
}

const previewAccent = computed(() => {
  const candidate = fields.value.theme_color.trim()
  return /^#[0-9a-f]{6}$/i.test(candidate) ? candidate : brandColorPresets[0].value
})

const previewLabel = computed(() =>
  packageName.value
    ? current.value?.name || 'Paketstandard'
    : fields.value.name.trim() || fields.value.short_name.trim() || 'Vorschau',
)

async function updateImage(key: 'logo' | 'icon', clear = false) {
  if (busy.value || props.ctx.signal.aborted || (clear && remove.value !== key)) return
  busy.value = true
  message.value = ''
  try {
    if (key === 'logo' && asset.value && clear) {
      const next = await clearLogo(props.ctx, asset.value)
      if (props.ctx.signal.aborted) return
      asset.value = next
      selected.value = undefined
      await refresh(true)
    } else if (key === 'icon' && icon.value && (clear || image.value)) {
      const color = current.value?.theme_color || previewAccent.value
      const next = await setIcon(props.ctx, config, icon.value, clear ? undefined : image.value, color)
      if (props.ctx.signal.aborted) return
      icon.value = next
      image.value = undefined
      await refresh(true)
    } else return
    if (props.ctx.signal.aborted) return
    message.value = 'Bild aktualisiert.'
    messageTone.value = 'success'
  } catch {
    if (!props.ctx.signal.aborted) {
      message.value = 'Änderung nicht bestätigt. Bitte Dateiformat und Version prüfen.'
      messageTone.value = 'destructive'
    }
  } finally {
    if (!props.ctx.signal.aborted) {
      busy.value = false
      remove.value = undefined
    }
  }
}
async function saveLogo() {
  if (!selected.value || busy.value || props.ctx.signal.aborted || asset.value === undefined) return
  busy.value = true
  message.value = ''
  try {
    const next = await uploadLogo(
      props.ctx,
      config,
      asset.value?.version ?? 0,
      installation.value ?? current.value?.installation_id ?? asset.value?.installation_id,
      selected.value,
    )
    if (props.ctx.signal.aborted) return
    asset.value = next
    selected.value = undefined
    await refresh(true)
    if (props.ctx.signal.aborted) return
    message.value = 'Logo gespeichert.'
    messageTone.value = 'success'
  } catch {
    if (!props.ctx.signal.aborted) {
      message.value = 'Logo nicht bestätigt. Bitte prüfe Format, Größe und aktuelle Version.'
      messageTone.value = 'destructive'
    }
  } finally {
    if (!props.ctx.signal.aborted) busy.value = false
  }
}
async function load() {
  if (busy.value || props.ctx.signal.aborted) return
  busy.value = true
  failed.value = undefined
  remove.value = undefined
  packageName.value = false
  links.value = icon.value = image.value = undefined
  current.value = asset.value = undefined
  selected.value = undefined
  confirmation.value = message.value = ''
  messageTone.value = 'info'
  try {
    const snapshot = await readPublicBrand(props.ctx.client, props.ctx.signal, installation.value)
    if (props.ctx.signal.aborted) return
    if (props.ctx.academy) {
      const [currentLinks, currentIcon] = await Promise.all([
        brandLinks(props.ctx.client, props.ctx.signal, props.ctx.academy.installationId),
        readIcon(props.ctx),
      ])
      if (props.ctx.signal.aborted) return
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
    if (!props.ctx.signal.aborted) failed.value = adminFailure(cause)
  } finally {
    if (!props.ctx.signal.aborted) busy.value = false
  }
}
void load()
async function save() {
  if (busy.value || props.ctx.signal.aborted || current.value === undefined) return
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
      if (props.ctx.signal.aborted) return
      current.value = saved.branding
      links.value = saved.links
    } else {
      const saved = await saveBrand(
        props.ctx,
        current.value,
        fields.value,
        confirmation.value,
        installation.value,
      )
      if (props.ctx.signal.aborted) return
      current.value = saved
    }
    await refresh(true)
    if (props.ctx.signal.aborted) return
    message.value = 'Erscheinungsbild gespeichert.'
    messageTone.value = 'success'
  } catch {
    if (!props.ctx.signal.aborted) {
      message.value = 'Nicht bestätigt. Prüfe die Eingaben und lade bei Konflikten den aktuellen Stand.'
      messageTone.value = 'destructive'
    }
  } finally {
    if (!props.ctx.signal.aborted) {
      confirmation.value = ''
      busy.value = false
    }
  }
}
</script>
<template>
  <section class="grid min-w-0 gap-4">
    <PageHeader v-if="!embedded" :level="2" accent="lilac" title="Öffentliches Erscheinungsbild" />
    <UCard
      :class="['max-w-2xl', portalCardClass({ accent: 'lilac' })]"
      :ui="{ body: 'grid min-w-0 gap-4 p-5' }"
    >
      <h3 v-if="embedded" class="font-display text-xl font-semibold tracking-tight">
        Öffentliches Erscheinungsbild
      </h3>
      <AsyncState v-if="failed" :state="failed" @retry="load" />
      <AsyncState v-else-if="current === undefined" state="loading" />
      <form v-else class="grid gap-3" @submit.prevent="save">
        <div
          class="overflow-hidden rounded-xl border border-hairline bg-surface-muted/35"
          aria-label="Vorschau Kopfzeile"
        >
          <svg viewBox="0 0 100 2" preserveAspectRatio="none" class="block h-1.5 w-full" aria-hidden="true">
            <rect width="100" height="2" :fill="previewAccent" />
          </svg>
          <div class="flex items-center gap-3 px-4 py-3">
            <img
              v-if="asset?.png_base64"
              :src="'data:image/png;base64,' + asset.png_base64"
              alt="Logo-Vorschau"
              class="h-8 max-w-28 object-contain"
            />
            <svg v-else viewBox="0 0 28 28" class="size-7 shrink-0 rounded-md" aria-hidden="true">
              <rect width="28" height="28" rx="6" :fill="previewAccent" />
            </svg>
            <div class="min-w-0 flex-1">
              <p class="truncate font-display text-sm font-semibold">{{ previewLabel }}</p>
              <p class="text-xs text-muted-foreground tabular-nums">
                {{ packageName ? 'Paketstandard' : fields.short_name || 'Kurzname' }} ·
                {{ previewAccent }}
              </p>
            </div>
          </div>
        </div>
        <p class="text-sm text-muted-foreground tabular-nums">
          Diese Angaben gelten für die gesamte Installation. Version {{ current?.version ?? 0 }}
        </p>
        <UButton
          v-if="links"
          type="button"
          color="neutral"
          variant="outline"
          class="justify-self-start rounded-full"
          :disabled="busy"
          @click="packageName = !packageName"
          >{{
            packageName ? 'Eigenen Namen verwenden' : 'Paketstandard für Name und Farbe verwenden'
          }}</UButton
        >
        <template v-if="!packageName">
          <label class="grid gap-1 text-sm font-medium"
            >Name<UInput v-model="fields.name" maxlength="72" required :disabled="busy"
          /></label>
          <label class="grid gap-1 text-sm font-medium"
            >Kurzname<UInput v-model="fields.short_name" maxlength="20" required :disabled="busy"
          /></label>
          <label class="grid gap-1 text-sm font-medium"
            >Designfarbe (Raute und sechs Hexadezimalstellen)<UInput
              v-model="fields.theme_color"
              maxlength="7"
              required
              :disabled="busy"
          /></label>
          <div class="flex flex-wrap items-center gap-2" role="group" aria-label="Farbvorlagen">
            <UButton
              v-for="preset in brandColorPresets"
              :key="preset.value"
              type="button"
              size="sm"
              :color="fields.theme_color.toLowerCase() === preset.value ? 'primary' : 'neutral'"
              :variant="fields.theme_color.toLowerCase() === preset.value ? 'soft' : 'outline'"
              class="rounded-full"
              :disabled="busy"
              :aria-pressed="fields.theme_color.toLowerCase() === preset.value"
              @click="fields.theme_color = preset.value"
            >
              <svg viewBox="0 0 16 16" class="size-3.5 shrink-0 rounded-full" aria-hidden="true">
                <rect width="16" height="16" rx="8" :fill="preset.value" />
              </svg>
              {{ preset.label }}
            </UButton>
          </div>
        </template>
        <template v-if="links">
          <p class="text-sm text-muted-foreground tabular-nums">
            Öffentliche Links · Version {{ links.version }}. Leere Felder entfernen den Link.
          </p>
          <div v-for="[key, label] in academyPublicLinkFields" :key="key" class="grid gap-1.5">
            <label class="grid gap-1 text-sm font-medium"
              >{{ label
              }}<UInput
                v-model="urls[key]"
                type="url"
                maxlength="500"
                placeholder="https://"
                :disabled="busy"
            /></label>
            <div v-if="safePublicUrl(urls[key])" class="flex flex-wrap items-center gap-2">
              <UButton
                type="button"
                size="sm"
                color="neutral"
                variant="outline"
                class="rounded-full"
                :icon="copiedUrlKey === key ? 'i-lucide-check' : 'i-lucide-copy'"
                @click="copyPublicUrl(key, urls[key])"
              >
                {{ copiedUrlKey === key ? 'Kopiert' : 'Link kopieren' }}
              </UButton>
              <UButton
                size="sm"
                color="neutral"
                variant="ghost"
                class="rounded-full"
                icon="i-lucide-external-link"
                :href="safePublicUrl(urls[key])"
                external
                target="_blank"
                rel="noopener noreferrer"
              >
                Öffnen
              </UButton>
            </div>
          </div>
        </template>
        <label class="grid gap-1 text-sm font-medium"
          >{{
            packageName
              ? 'Paketstandard mit „Standard“ bestätigen'
              : 'Zur Bestätigung den neuen Namen wiederholen'
          }}<UInput v-model="confirmation" required autocomplete="off" :disabled="busy"
        /></label>
        <UAlert
          v-if="message"
          :color="messageTone === 'destructive' ? 'error' : messageTone"
          variant="subtle"
          :role="messageTone === 'destructive' ? 'alert' : 'status'"
          :description="message"
        />
        <div class="flex flex-wrap gap-2">
          <UButton
            type="submit"
            color="primary"
            variant="solid"
            class="rounded-full"
            :disabled="
              busy || !confirmation || confirmation !== (packageName ? 'Standard' : fields.name.trim())
            "
            >Änderung speichern</UButton
          ><UButton
            type="button"
            color="neutral"
            variant="outline"
            class="rounded-full"
            :disabled="busy"
            @click="load"
            >Neu laden</UButton
          >
        </div>
      </form>
      <section
        v-if="asset !== undefined && !failed"
        class="grid min-w-0 gap-3 border-t border-hairline/80 pt-4"
      >
        <h3 class="font-display font-semibold tabular-nums">Logo · Version {{ asset?.version ?? 0 }}</h3>
        <img
          v-if="logoPreviewUrl || asset?.png_base64"
          :src="logoPreviewUrl || 'data:image/png;base64,' + asset!.png_base64"
          :alt="logoPreviewUrl ? 'Vorschau des neuen Logos' : 'Aktuelles Logo'"
          class="max-h-20 max-w-full object-contain"
        />
        <p v-if="logoPreviewUrl" class="text-xs text-muted-foreground">Vorschau vor dem Speichern.</p>
        <PortalFilePicker
          label="Logo auswählen"
          accept="image/png"
          :disabled="busy"
          @select="selected = $event"
        />
        <p class="text-sm text-muted-foreground wrap-anywhere">{{ selected?.name }} PNG bis 256 KiB</p>
        <div class="flex flex-wrap gap-2">
          <UButton
            type="button"
            color="neutral"
            variant="outline"
            class="rounded-full"
            :disabled="busy || !selected"
            @click="saveLogo"
            >Logo für diese Installation speichern</UButton
          >
          <UButton
            v-if="asset?.png_base64"
            type="button"
            color="neutral"
            variant="outline"
            class="rounded-full"
            :disabled="busy"
            @click="remove = 'logo'"
            >Paketlogo verwenden</UButton
          >
        </div>
      </section>
      <section v-if="icon && !failed" class="grid min-w-0 gap-3 border-t border-hairline/80 pt-4">
        <h3 class="font-display font-semibold tabular-nums">App-Symbol · Version {{ icon.version }}</h3>
        <img
          v-if="iconPreviewUrl || iconThumbnailUrl"
          :src="iconPreviewUrl || iconThumbnailUrl"
          :alt="iconPreviewUrl ? 'Vorschau des neuen App-Symbols' : 'Aktuelles App-Symbol'"
          class="size-16 rounded-xl border border-hairline bg-surface-muted/40 object-contain"
        />
        <p v-if="iconPreviewUrl" class="text-xs text-muted-foreground">Vorschau vor dem Veröffentlichen.</p>
        <p class="text-sm text-muted-foreground">
          {{ icon.custom ? 'Eigenes Symbol' : 'Paketsymbol' }} · PNG, 512 × 512 Pixel, bis 1 MB
        </p>
        <PortalFilePicker
          label="App-Symbol auswählen"
          accept="image/png"
          :disabled="busy"
          @select="image = $event"
        />
        <p v-if="image" class="text-sm wrap-anywhere">{{ image.name }}</p>
        <div class="flex flex-wrap gap-2">
          <UButton
            type="button"
            color="neutral"
            variant="outline"
            class="rounded-full"
            :disabled="busy || !image"
            @click="updateImage('icon')"
            >App-Symbol veröffentlichen</UButton
          >
          <UButton
            v-if="icon.custom"
            type="button"
            color="neutral"
            variant="outline"
            class="rounded-full"
            :disabled="busy"
            @click="remove = 'icon'"
            >Paketsymbol verwenden</UButton
          >
        </div>
      </section>
      <UCard
        v-if="remove"
        :class="portalCardClass({ accent: 'peach', surface: 'tinted' })"
        :ui="{ body: 'grid gap-3 p-4 text-sm' }"
      >
        <p>
          {{ remove === 'logo' ? 'Eigenes Logo' : 'Eigenes App-Symbol' }} entfernen und den Paketstandard
          verwenden?
        </p>
        <div class="flex flex-wrap gap-2">
          <UButton
            type="button"
            color="error"
            variant="solid"
            class="rounded-full"
            :disabled="busy"
            @click="updateImage(remove, true)"
            >Entfernen bestätigen</UButton
          >
          <UButton
            type="button"
            color="neutral"
            variant="outline"
            class="rounded-full"
            :disabled="busy"
            @click="remove = undefined"
            >Abbrechen</UButton
          >
        </div>
      </UCard>
    </UCard>
  </section>
</template>
