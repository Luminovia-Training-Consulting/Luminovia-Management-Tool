<script setup lang="ts">
import { ref } from 'vue'
import { safeLinkHref, type FormatAction } from '~/lib/course-studio-rich'

defineProps<{ disabled?: boolean }>()
const emit = defineEmits<{ format: [action: FormatAction, href?: string] }>()

const linkOpen = ref(false)
const linkUrl = ref('https://')
const linkError = ref('')

function insertLink() {
  const safe = safeLinkHref(linkUrl.value)
  if (!safe) {
    linkError.value = 'Bitte eine gültige URL (https://, http://, mailto: oder /pfad) eingeben.'
    return
  }
  linkError.value = ''
  emit('format', 'link', safe)
  linkOpen.value = false
  linkUrl.value = 'https://'
}
</script>
<template>
  <div class="flex flex-wrap items-center gap-1" role="toolbar" aria-label="Textformatierung">
    <UButton
      size="xs"
      color="neutral"
      variant="outline"
      icon="i-lucide-bold"
      aria-label="Fett"
      title="Fett"
      :disabled="disabled"
      @click="emit('format', 'bold')"
    />
    <UButton
      size="xs"
      color="neutral"
      variant="outline"
      icon="i-lucide-italic"
      aria-label="Kursiv"
      title="Kursiv"
      :disabled="disabled"
      @click="emit('format', 'italic')"
    />
    <UButton
      size="xs"
      color="neutral"
      variant="outline"
      icon="i-lucide-heading-2"
      aria-label="Überschrift"
      title="Überschrift"
      :disabled="disabled"
      @click="emit('format', 'heading')"
    />
    <UButton
      size="xs"
      color="neutral"
      variant="outline"
      icon="i-lucide-list"
      aria-label="Liste"
      title="Liste"
      :disabled="disabled"
      @click="emit('format', 'list')"
    />
    <UButton
      size="xs"
      color="neutral"
      variant="outline"
      icon="i-lucide-code"
      aria-label="Code"
      title="Code"
      :disabled="disabled"
      @click="emit('format', 'code')"
    />
    <UPopover v-model:open="linkOpen">
      <UButton
        size="xs"
        color="neutral"
        variant="outline"
        icon="i-lucide-link"
        aria-label="Link einfügen"
        title="Link einfügen"
        :disabled="disabled"
      />
      <template #content>
        <div class="grid w-72 gap-2 p-3">
          <UFormField label="Link-Adresse" :error="linkError || undefined">
            <UInput
              v-model="linkUrl"
              placeholder="https://example.org"
              class="w-full"
              @keyup.enter="insertLink"
            />
          </UFormField>
          <div class="flex justify-end gap-2">
            <UButton size="xs" color="neutral" variant="outline" @click="linkOpen = false">
              Abbrechen
            </UButton>
            <UButton size="xs" color="primary" variant="solid" @click="insertLink">Einfügen</UButton>
          </div>
        </div>
      </template>
    </UPopover>
  </div>
</template>
