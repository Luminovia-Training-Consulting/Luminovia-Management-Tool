<script setup lang="ts">
import PageHeader from '~/components/atoms/PageHeader.vue'

defineProps<{
  title: string
  jobId: string
  canEdit: boolean
  canDuplicate: boolean
  duplicating: boolean
  canArchive: boolean
  canDelete: boolean
}>()

const emit = defineEmits<{
  edit: []
  duplicate: []
  archive: []
  delete: []
}>()
</script>
<template>
  <PageHeader :level="2" accent="peach" eyebrow="Auftragsverwaltung" :title="title">
    <template #actions>
      <UButton to="/job-board" color="neutral" variant="outline" class="rounded-full"
        >Zur Auftragsverwaltung</UButton
      >
      <UButton
        :to="{ path: '/jobs', query: { job: jobId } }"
        color="neutral"
        variant="outline"
        class="rounded-full"
        >Angebot öffnen</UButton
      >
      <UButton
        v-if="canEdit"
        color="neutral"
        variant="outline"
        icon="i-lucide-pencil"
        class="rounded-full"
        @click="emit('edit')"
      >
        Bearbeiten
      </UButton>
      <UButton
        v-if="canDuplicate"
        color="neutral"
        variant="outline"
        icon="i-lucide-copy"
        class="rounded-full"
        :disabled="duplicating"
        @click="emit('duplicate')"
      >
        {{ duplicating ? 'Wird dupliziert …' : 'Duplizieren' }}
      </UButton>
      <UButton
        v-if="canArchive"
        color="neutral"
        variant="outline"
        icon="i-lucide-archive"
        class="rounded-full"
        @click="emit('archive')"
      >
        Archivieren
      </UButton>
      <UButton
        v-if="canDelete"
        color="error"
        variant="outline"
        icon="i-lucide-trash-2"
        class="rounded-full"
        @click="emit('delete')"
      >
        Auftrag löschen
      </UButton>
    </template>
  </PageHeader>
</template>
