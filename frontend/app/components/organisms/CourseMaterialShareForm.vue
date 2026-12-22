<script setup lang="ts">
import { computed } from 'vue'
import { FileUp, Paperclip } from 'lucide-vue-next'
import { acceptedFiles } from '~/lib/document-upload'
import {
  audienceLabels,
  type Audience,
  type CourseWorkspace,
  type ReviewedVersion,
} from '~/lib/course-workspace'
import FieldLabel from '~/components/atoms/FieldLabel.vue'
import Badge from '~/components/ui/Badge.vue'
import Button from '~/components/ui/Button.vue'
import FilePicker from '~/components/ui/FilePicker.vue'
import Select from '~/components/ui/Select.vue'

const props = defineProps<{
  workspace: CourseWorkspace
  busy: boolean
  reviewed?: ReviewedVersion[]
  upload?: { file: File; key: string; version?: string }
}>()

const chosen = defineModel<string>('chosen', { required: true })
const audience = defineModel<Audience>('audience', { required: true })
const category = defineModel<'material' | 'report'>('category', { required: true })

defineEmits<{
  switchSource: []
  select: [file: File]
  submit: []
}>()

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
        <FileUp class="size-4 text-tone" aria-hidden="true" />
        Material dem Kurs zuordnen
      </h3>
      <p class="text-xs text-muted-foreground">
        Hochgeladene Dateien werden geprüft und direkt diesem Kurs zugeordnet.
      </p>
    </div>

    <div class="grid gap-3 rounded-xl border border-hairline/80 bg-surface-muted/40 p-4">
      <div class="flex flex-wrap items-center justify-between gap-2">
        <span class="text-xs font-medium text-muted-foreground">1. Datei oder geprüfte Version wählen</span>
        <Button
          v-if="!workspace.academy && workspace.access.manager && !upload?.version"
          type="button"
          variant="tinted"
          size="sm"
          shape="pill"
          :disabled="busy"
          @click="$emit('switchSource')"
          >{{ reviewed ? 'Neue Datei hochladen' : 'Geprüfte Datei auswählen' }}</Button
        >
      </div>

      <template v-if="reviewed">
        <FieldLabel v-if="reviewed.length" label="Geprüfte Version">
          <Select v-model="chosen" :disabled="busy" required>
            <option value="">Datei auswählen</option>
            <option v-for="row in reviewed" :key="row.id" :value="row.id">
              {{ row.name }} · Version {{ row.version }}
            </option>
          </Select>
        </FieldLabel>
        <p v-else class="text-muted-foreground">Keine geprüften Dateien verfügbar.</p>
      </template>
      <FilePicker
        v-else
        label="Kursdatei auswählen"
        :accept="acceptedFiles"
        :disabled="busy"
        @select="$emit('select', $event)"
      />
      <div
        v-if="upload && !reviewed"
        class="flex flex-wrap items-center justify-between gap-2 rounded-xl border border-hairline/80 bg-card px-3 py-2 text-xs"
      >
        <span class="flex min-w-0 items-center gap-2 wrap-anywhere">
          <Paperclip class="size-3.5 shrink-0 text-muted-foreground" aria-hidden="true" />
          <span class="font-medium">{{ upload.file.name }}</span>
          <span v-if="formattedSize" class="text-muted-foreground tabular-nums">{{ formattedSize }}</span>
        </span>
        <Badge :variant="upload.version ? 'success' : 'secondary'">
          {{ upload.version ? 'Hochgeladen' : 'Bereit' }}
        </Badge>
      </div>
    </div>

    <div class="grid gap-3 rounded-xl border border-hairline/80 bg-surface-muted/40 p-4">
      <span class="text-xs font-medium text-muted-foreground">2. Freigabe &amp; Kategorie</span>
      <div class="grid gap-3 sm:grid-cols-2">
        <FieldLabel label="Sichtbar für">
          <Select v-model="audience" :disabled="busy || !!upload?.version">
            <option v-for="(label, key) in audienceLabels" :key="key" :value="key">{{ label }}</option>
          </Select>
        </FieldLabel>
        <FieldLabel v-if="workspace.lms" label="Kategorie">
          <Select v-model="category" :disabled="busy || !!upload?.version">
            <option value="material">Material</option>
            <option value="report">Bericht</option>
          </Select>
        </FieldLabel>
      </div>
    </div>

    <Button
      type="submit"
      shape="pill"
      class="justify-self-start"
      :disabled="busy || (reviewed ? !chosen : !upload)"
      >{{
        reviewed
          ? 'Version freigeben'
          : upload?.version
            ? 'Freigabe erneut versuchen'
            : 'Hochladen und freigeben'
      }}</Button
    >
  </form>
</template>
