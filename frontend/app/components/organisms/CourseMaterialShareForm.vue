<script setup lang="ts">
import { acceptedFiles } from '~/lib/document-upload'
import {
  audienceLabels,
  type Audience,
  type CourseWorkspace,
  type ReviewedVersion,
} from '~/lib/course-workspace'
import Button from '~/components/ui/Button.vue'
import Select from '~/components/ui/Select.vue'
import FilePicker from '~/components/ui/FilePicker.vue'

defineProps<{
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
</script>

<template>
  <form class="grid min-w-0 gap-3 border-t border-hairline pt-4" @submit.prevent="$emit('submit')">
    <h3 class="font-semibold">Material freigeben</h3>
    <Button
      v-if="!workspace.academy && workspace.access.manager && !upload?.version"
      variant="outline"
      :disabled="busy"
      @click="$emit('switchSource')"
      >{{ reviewed ? 'Neue Datei hochladen' : 'Geprüfte Datei auswählen' }}</Button
    >
    <template v-if="reviewed">
      <label v-if="reviewed.length" class="grid min-w-0 gap-1"
        >Geprüfte Version
        <Select v-model="chosen" :disabled="busy" required>
          <option value="">Datei auswählen</option>
          <option v-for="row in reviewed" :key="row.id" :value="row.id">
            {{ row.name }} · Version {{ row.version }}
          </option>
        </Select>
      </label>
      <p v-else class="text-muted-foreground">Keine geprüften Dateien verfügbar.</p>
    </template>
    <FilePicker
      v-else
      label="Kursdatei auswählen"
      :accept="acceptedFiles"
      :disabled="busy"
      @select="$emit('select', $event)"
    />
    <p v-if="upload && !reviewed" class="wrap-anywhere">
      {{ upload.file.name }} {{ upload.version ? '· Hochgeladen' : '' }}
    </p>
    <label class="grid min-w-0 gap-1"
      >Sichtbar für
      <Select v-model="audience" :disabled="busy || !!upload?.version">
        <option v-for="(label, key) in audienceLabels" :key="key" :value="key">{{ label }}</option>
      </Select>
    </label>
    <label v-if="workspace.lms" class="grid gap-1"
      >Kategorie
      <Select v-model="category" :disabled="busy || !!upload?.version">
        <option value="material">Material</option>
        <option value="report">Bericht</option>
      </Select>
    </label>
    <Button type="submit" :disabled="busy || (reviewed ? !chosen : !upload)">{{
      reviewed
        ? 'Version freigeben'
        : upload?.version
          ? 'Freigabe erneut versuchen'
          : 'Hochladen und freigeben'
    }}</Button>
  </form>
</template>
