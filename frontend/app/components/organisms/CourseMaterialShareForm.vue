<script setup lang="ts">
import { computed } from 'vue'
import { acceptedFilesWithZip } from '~/lib/document-upload'
import {
  audienceLabels,
  type Audience,
  type CourseWorkspace,
  type ReviewedVersion,
} from '~/lib/course-workspace'
import { fromSelectValue, selectItem, toSelectValue } from '~/lib/select-items'
import FieldLabel from '~/components/atoms/FieldLabel.vue'
import PortalFilePicker from '~/components/atoms/PortalFilePicker.vue'

const props = defineProps<{
  workspace: CourseWorkspace
  busy: boolean
  reviewed?: ReviewedVersion[]
  upload?: { file: File; key: string; version?: string }
  uploads?: { file: File; key: string; version?: string }[]
}>()

const chosen = defineModel<string>('chosen', { required: true })
const audience = defineModel<Audience>('audience', { required: true })
const category = defineModel<'material' | 'report'>('category', { required: true })

defineEmits<{
  switchSource: []
  select: [file: File]
  files: [files: File[]]
  submit: []
}>()

const reviewedItems = computed(() => [
  selectItem('Datei auswählen', ''),
  ...(props.reviewed ?? []).map((row) => selectItem(`${row.name} · Version ${row.version}`, row.id)),
])

const audienceItems = Object.entries(audienceLabels).map(([key, label]) => selectItem(label, key))
const categoryItems = [selectItem('Material', 'material'), selectItem('Bericht', 'report')]

function updateAudience(value: unknown) {
  const next = fromSelectValue(value)
  if (next === 'staff' || next === 'client' || next === 'participants' || next === 'all') {
    audience.value = next
  }
}

function updateCategory(value: unknown) {
  if (value === 'material' || value === 'report') category.value = value
}

const formattedSize = computed(() => {
  const bytes = props.upload?.file.size
  if (bytes === undefined) return ''
  if (bytes < 1024) return `${bytes} B`
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`
  return `${(bytes / (1024 * 1024)).toFixed(1)} MB`
})
</script>

<template>
  <form class="grid min-w-0 gap-4 text-sm" @submit.prevent="$emit('submit')">
    <div class="space-y-1">
      <h3 class="flex items-center gap-2 font-display text-base font-semibold tracking-tight">
        <UIcon name="i-lucide-file-up" class="size-4 text-tone" aria-hidden="true" />
        Material dem Kurs zuordnen
      </h3>
      <p class="text-xs text-muted">Hochgeladene Dateien werden geprüft und direkt diesem Kurs zugeordnet.</p>
    </div>

    <div class="grid gap-3 rounded-xl border border-hairline/80 bg-surface-muted/40 p-4">
      <div class="flex flex-wrap items-center justify-between gap-2">
        <span class="text-xs font-medium text-muted">1. Datei oder geprüfte Version wählen</span>
        <UButton
          v-if="!workspace.academy && workspace.access.manager && !upload?.version"
          type="button"
          color="primary"
          variant="soft"
          size="sm"
          class="rounded-full"
          :disabled="busy"
          @click="$emit('switchSource')"
          >{{ reviewed ? 'Neue Datei hochladen' : 'Geprüfte Datei auswählen' }}</UButton
        >
      </div>

      <template v-if="reviewed">
        <FieldLabel v-if="reviewed.length" label="Geprüfte Version">
          <USelect
            :model-value="toSelectValue(chosen)"
            :items="reviewedItems"
            :disabled="busy"
            required
            class="w-full"
            @update:model-value="chosen = fromSelectValue($event)"
          />
        </FieldLabel>
        <p v-else class="text-muted">Keine geprüften Dateien verfügbar.</p>
      </template>
      <PortalFilePicker
        v-else
        label="Kursdatei oder ZIP-Archiv auswählen"
        :accept="acceptedFilesWithZip"
        multiple
        :disabled="busy"
        @select="$emit('select', $event)"
        @files="$emit('files', $event)"
      />
      <div v-if="uploads?.length && !reviewed" class="grid gap-1.5">
        <div
          v-for="item in uploads"
          :key="item.key"
          class="flex flex-wrap items-center justify-between gap-2 rounded-xl border border-hairline/80 bg-default px-3 py-2 text-xs"
        >
          <span class="flex min-w-0 items-center gap-2 wrap-anywhere">
            <UIcon name="i-lucide-paperclip" class="size-3.5 shrink-0 text-muted" aria-hidden="true" />
            <span class="font-medium">{{ item.file.name }}</span>
          </span>
          <UBadge :color="item.version ? 'success' : 'neutral'" variant="subtle">
            {{ item.version ? 'Hochgeladen' : 'Bereit' }}
          </UBadge>
        </div>
      </div>
      <div
        v-else-if="upload && !reviewed"
        class="flex flex-wrap items-center justify-between gap-2 rounded-xl border border-hairline/80 bg-default px-3 py-2 text-xs"
      >
        <span class="flex min-w-0 items-center gap-2 wrap-anywhere">
          <UIcon name="i-lucide-paperclip" class="size-3.5 shrink-0 text-muted" aria-hidden="true" />
          <span class="font-medium">{{ upload.file.name }}</span>
          <span v-if="formattedSize" class="text-muted tabular-nums">{{ formattedSize }}</span>
        </span>
        <UBadge :color="upload.version ? 'success' : 'neutral'" variant="subtle">
          {{ upload.version ? 'Hochgeladen' : 'Bereit' }}
        </UBadge>
      </div>
    </div>

    <div class="grid gap-3 rounded-xl border border-hairline/80 bg-surface-muted/40 p-4">
      <span class="text-xs font-medium text-muted">2. Freigabe &amp; Kategorie</span>
      <div class="grid gap-3 sm:grid-cols-2">
        <FieldLabel label="Sichtbar für">
          <USelect
            :model-value="audience"
            :items="audienceItems"
            :disabled="busy || !!upload?.version"
            class="w-full"
            @update:model-value="updateAudience"
          />
        </FieldLabel>
        <FieldLabel v-if="workspace.lms" label="Kategorie">
          <USelect
            :model-value="category"
            :items="categoryItems"
            :disabled="busy || !!upload?.version"
            class="w-full"
            @update:model-value="updateCategory"
          />
        </FieldLabel>
      </div>
    </div>

    <UButton
      type="submit"
      color="primary"
      variant="solid"
      class="justify-self-start rounded-full"
      :disabled="busy || (reviewed ? !chosen : !(upload || uploads?.length))"
      >{{
        reviewed
          ? 'Version freigeben'
          : upload?.version
            ? 'Freigabe erneut versuchen'
            : 'Hochladen und freigeben'
      }}</UButton
    >
  </form>
</template>
