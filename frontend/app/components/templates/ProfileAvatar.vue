<script setup lang="ts">
import { shallowRef, ref, computed, onUnmounted, onMounted } from 'vue'
import { useRuntimeConfig } from '#imports'
import { useProfileAvatar } from '~/composables/useProfileAvatar'
import { avatarVersion, readAvatar, selectAvatar } from '~/lib/profile-avatar'
import type { RequestContext } from '~/lib/scoped-rpc'
import Card from '~/components/ui/Card.vue'
import FilePicker from '~/components/ui/FilePicker.vue'
import Button from '~/components/ui/Button.vue'
const { ctx } = defineProps<{ ctx: RequestContext }>()
const config = useRuntimeConfig().public
const profileAvatar = useProfileAvatar()
const saved = ref<string | null>(),
  src = ref(''),
  previewSrc = ref(''),
  asset = shallowRef<File>(),
  message = ref(''),
  failed = ref(false),
  busy = ref(false),
  clearing = ref(false)
const shownSrc = computed(() => (clearing.value ? '' : previewSrc.value || src.value))
function cleanPreview() {
  if (previewSrc.value) URL.revokeObjectURL(previewSrc.value)
  previewSrc.value = ''
}
function clean() {
  cleanPreview()
  if (src.value) URL.revokeObjectURL(src.value)
  src.value = ''
}
function onSelect(file: File) {
  cleanPreview()
  asset.value = file
  previewSrc.value = URL.createObjectURL(file)
}
onUnmounted(clean)
async function load() {
  clean()
  saved.value = undefined
  clearing.value = false
  asset.value = undefined
  busy.value = true
  message.value = ''
  failed.value = false
  try {
    saved.value = await avatarVersion(ctx)
    if (saved.value) {
      const image = await readAvatar(ctx, config, saved.value)
      if (!ctx.signal.aborted) {
        src.value = URL.createObjectURL(image)
        profileAvatar.setAvatar(saved.value, image, ctx.session.user.id)
      }
    } else if (!ctx.signal.aborted) {
      profileAvatar.setAvatar(null, null, ctx.session.user.id)
    }
  } catch {
    failed.value = true
    message.value = 'Profilbild konnte nicht geladen werden.'
  } finally {
    busy.value = false
  }
}
onMounted(load)
async function save() {
  if (busy.value || saved.value === undefined || !navigator.onLine || (!clearing.value && !asset.value))
    return
  const cleared = clearing.value
  busy.value = true
  message.value = ''
  failed.value = false
  try {
    await selectAvatar(ctx, config, saved.value, cleared ? undefined : asset.value)
    if (cleared) profileAvatar.setAvatar(null, null, ctx.session.user.id)
    await load()
    if (failed.value) profileAvatar.invalidate(ctx.session.user.id)
    else message.value = 'Profilbild aktualisiert.'
  } catch {
    failed.value = true
    message.value = 'Änderung nicht bestätigt. Bitte Bildformat und aktuellen Stand prüfen.'
  } finally {
    busy.value = clearing.value = false
  }
}
</script>
<template>
  <Card accent="lilac" class="grid min-w-0 gap-3 rounded-2xl p-5">
    <h2 class="font-display text-lg font-semibold tracking-tight">Profilbild</h2>
    <img
      v-if="shownSrc"
      :src="shownSrc"
      :alt="previewSrc ? 'Vorschau des ausgewählten Profilbilds' : 'Aktuelles Profilbild'"
      class="size-24 rounded-full object-cover"
    />
    <p class="text-sm text-muted-foreground">
      PNG, JPEG oder WebP unter 1 MB. Das Bild wird quadratisch zugeschnitten.
    </p>
    <template v-if="saved !== undefined">
      <template v-if="!clearing">
        <FilePicker
          label="Bild auswählen"
          accept="image/png,image/jpeg,image/webp"
          :disabled="busy"
          @select="onSelect"
        />
        <p v-if="asset" class="text-sm wrap-anywhere">{{ asset.name }}</p>
      </template>
      <p v-else>Das Profilbild wird ausgeblendet. Die Datei bleibt erhalten.</p>
      <div class="flex flex-wrap gap-2">
        <Button :disabled="busy || (!asset && !clearing)" @click="save">{{
          clearing ? 'Ausblenden bestätigen' : 'Bild speichern'
        }}</Button>
        <Button v-if="saved" variant="outline" :disabled="busy" @click="clearing = !clearing">{{
          clearing ? 'Abbrechen' : 'Bild ausblenden'
        }}</Button>
      </div>
    </template>
    <p v-if="message" role="status">{{ message }}</p>
    <Button v-if="failed" class="justify-self-start" variant="outline" :disabled="busy" @click="load"
      >Neu laden</Button
    >
  </Card>
</template>
