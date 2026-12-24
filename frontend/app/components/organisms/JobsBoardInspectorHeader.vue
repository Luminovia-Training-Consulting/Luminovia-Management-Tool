<script setup lang="ts">
import { jobCustomer, jobMode, jobStatus, type JobDetail } from '~/lib/jobs'

defineProps<{
  detail?: JobDetail
  canManage: boolean
  canEdit: boolean
  canArchive: boolean
  canDelete: boolean
  duplicating: boolean
  archiving: boolean
  duplicateNotice: string
  duplicateError: string
}>()

const emit = defineEmits<{
  back: []
  edit: []
  duplicate: []
  archive: []
  delete: []
}>()
</script>

<template>
  <div class="grid min-w-0 gap-5">
    <div class="flex flex-wrap items-center justify-between gap-2">
      <UButton
        color="neutral"
        variant="ghost"
        icon="i-lucide-arrow-left"
        class="-ml-2 rounded-full text-muted-foreground"
        @click="emit('back')"
      >
        Zurück zur Übersicht
      </UButton>
      <div v-if="detail && canManage" class="flex flex-wrap items-center gap-2">
        <UButton
          v-if="canEdit"
          color="neutral"
          variant="outline"
          size="sm"
          icon="i-lucide-pencil"
          class="rounded-full"
          @click="emit('edit')"
        >
          Bearbeiten
        </UButton>
        <UButton
          color="neutral"
          variant="outline"
          size="sm"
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
          size="sm"
          icon="i-lucide-archive"
          class="rounded-full"
          :disabled="archiving"
          @click="emit('archive')"
        >
          Archivieren
        </UButton>
        <UButton
          v-if="canDelete"
          color="neutral"
          variant="outline"
          size="sm"
          icon="i-lucide-trash-2"
          class="rounded-full text-danger hover:border-danger/60 hover:bg-danger/10"
          @click="emit('delete')"
        >
          Auftrag löschen
        </UButton>
      </div>
    </div>
    <UAlert
      v-if="duplicateNotice"
      color="success"
      variant="subtle"
      role="status"
      :description="duplicateNotice"
    />
    <UAlert v-if="duplicateError" color="error" variant="subtle" role="alert" :description="duplicateError" />
    <header
      v-if="detail"
      class="grid gap-4 rounded-3xl border border-hairline/90 bg-linear-to-br from-primary/15 via-card to-card p-6 shadow-xs sm:p-8"
    >
      <div class="flex flex-wrap items-center gap-2">
        <UBadge
          :color="detail.status === 'published' ? 'success' : 'neutral'"
          :variant="detail.status === 'published' ? 'subtle' : 'soft'"
          class="rounded-full px-3"
          >{{ jobStatus[detail.status] }}</UBadge
        >
        <UBadge v-if="detail.company_internal" color="neutral" variant="soft" class="rounded-full px-3"
          >Intern</UBadge
        >
        <UBadge color="neutral" variant="outline" class="rounded-full px-3">{{ jobMode(detail) }}</UBadge>
      </div>
      <h2 class="font-display text-2xl leading-tight font-bold tracking-tight wrap-anywhere sm:text-3xl">
        {{ detail.title }}
      </h2>
      <p v-if="jobCustomer(detail)" class="text-sm text-muted-foreground wrap-anywhere">
        Unternehmen: {{ jobCustomer(detail) }}
      </p>
    </header>
  </div>
</template>
