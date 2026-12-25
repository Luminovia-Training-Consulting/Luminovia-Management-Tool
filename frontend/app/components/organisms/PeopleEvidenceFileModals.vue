<script setup lang="ts">
import ProfileUpload from '~/components/molecules/ProfileUpload.vue'
import type { EvidenceFileKind } from '~/composables/people/usePeopleEvidenceFiles'
import type { ProfileFile } from '~/lib/profile'

defineProps<{
  labels: Record<EvidenceFileKind, string>
  renamingFile: ProfileFile | undefined
  renameError: string
  renaming: string
  replacingFile: ProfileFile | undefined
  replaceError: string
  sending: string
  archivingFile: ProfileFile | undefined
  archiveError: string
  deleting: string
}>()

const renameValue = defineModel<string>('renameValue', { required: true })

const emit = defineEmits<{
  closeRename: [open: boolean]
  submitRename: []
  closeReplace: [open: boolean]
  clearReplaceError: []
  replaceUpload: [file: File, request: string]
  closeArchive: [open: boolean]
  confirmArchive: []
}>()
</script>
<template>
  <UModal
    :open="!!renamingFile"
    title="Dokument umbenennen"
    :description="
      renamingFile ? 'Dateiname für ' + renamingFile.original_name + ' ändern.' : 'Dateiname ändern.'
    "
    :dismissible="!renaming"
    :ui="{ content: 'w-[min(36rem,calc(100%-2rem))] sm:max-w-none' }"
    @update:open="emit('closeRename', $event)"
  >
    <template #body>
      <form class="grid gap-4" @submit.prevent="emit('submitRename')">
        <div class="grid gap-1.5">
          <label for="managed-document-name" class="block text-sm font-medium leading-none">
            Neuer Dateiname
          </label>
          <UInput
            id="managed-document-name"
            v-model="renameValue"
            :maxlength="200"
            required
            :disabled="!!renaming"
            class="w-full"
          />
        </div>
        <UAlert v-if="renameError" color="error" variant="subtle" role="alert" :description="renameError" />
        <div class="flex flex-wrap justify-end gap-2">
          <UButton
            type="button"
            color="neutral"
            variant="outline"
            class="rounded-full"
            :disabled="!!renaming"
            @click="emit('closeRename', false)"
          >
            Abbrechen
          </UButton>
          <UButton
            type="submit"
            color="primary"
            variant="solid"
            class="rounded-full"
            :disabled="!!renaming || !renameValue.trim()"
          >
            {{ renaming ? 'Wird gespeichert …' : 'Speichern' }}
          </UButton>
        </div>
      </form>
    </template>
  </UModal>
  <UModal
    :open="!!replacingFile"
    title="Ersetzen / Neu hochladen"
    :description="
      replacingFile
        ? 'Neue Datei im Bereich ' + labels[replacingFile.kind] + ' hinterlegen.'
        : 'Neue Datei hinterlegen.'
    "
    :dismissible="!sending"
    :ui="{ content: 'w-[min(36rem,calc(100%-2rem))] sm:max-w-none' }"
    @update:open="emit('closeReplace', $event)"
  >
    <template #body>
      <div v-if="replacingFile" class="grid gap-4">
        <p class="text-sm text-muted">
          Aktuelle Datei:
          <strong class="wrap-anywhere text-default">{{ replacingFile.original_name }}</strong>
        </p>
        <UAlert
          color="info"
          variant="subtle"
          role="status"
          description="Die hochgeladene Datei wird als neues Dokument im Konto gespeichert. Die bisherige Datei bleibt erhalten, bis du sie archivierst."
        />
        <ProfileUpload
          :label="labels[replacingFile.kind]"
          :disabled="!!sending"
          :busy="sending === replacingFile.kind"
          :error="replaceError"
          notice=""
          @edit="emit('clearReplaceError')"
          @submit="(file, request) => emit('replaceUpload', file, request)"
        />
        <div class="flex justify-end">
          <UButton
            type="button"
            color="neutral"
            variant="outline"
            class="rounded-full"
            :disabled="!!sending"
            @click="emit('closeReplace', false)"
          >
            Abbrechen
          </UButton>
        </div>
      </div>
    </template>
  </UModal>
  <UModal
    :open="!!archivingFile"
    title="Dokument archivieren"
    description="Die Datei wird aus der aktiven Übersicht entfernt."
    :dismissible="!deleting"
    :ui="{ content: 'w-[min(36rem,calc(100%-2rem))] sm:max-w-none' }"
    @update:open="emit('closeArchive', $event)"
  >
    <template #body>
      <div v-if="archivingFile" class="grid gap-4">
        <p class="text-sm text-muted">
          Möchtest du
          <strong class="wrap-anywhere text-default">{{ archivingFile.original_name }}</strong>
          wirklich archivieren? Die Datei ist danach nicht mehr für Lehrkraft oder Kundschaft sichtbar.
        </p>
        <UAlert v-if="archiveError" color="error" variant="subtle" role="alert" :description="archiveError" />
        <div class="flex flex-wrap justify-end gap-2">
          <UButton
            type="button"
            color="neutral"
            variant="outline"
            class="rounded-full"
            :disabled="!!deleting"
            @click="emit('closeArchive', false)"
          >
            Abbrechen
          </UButton>
          <UButton
            type="button"
            color="error"
            variant="solid"
            class="rounded-full"
            :disabled="!!deleting"
            @click="emit('confirmArchive')"
          >
            {{ deleting ? 'Wird archiviert …' : 'Archivieren bestätigen' }}
          </UButton>
        </div>
      </div>
    </template>
  </UModal>
</template>
