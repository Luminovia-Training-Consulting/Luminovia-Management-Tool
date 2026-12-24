<script setup lang="ts">
import { audienceLabels, downloadable, type CourseResource } from '~/lib/course-workspace'
defineProps<{
  title: string
  items: CourseResource[]
  busy: boolean
  acknowledge: boolean
  readOnly?: boolean
}>()
defineEmits<{ download: [id: string]; ack: [id: string]; remove: [id: string] }>()
const removing = defineModel<string>('removing', { required: true })
</script>
<template>
  <section class="grid min-w-0 gap-2 text-sm">
    <h3 class="font-display text-base font-semibold tracking-tight">
      {{ title }} <span class="text-muted-foreground tabular-nums">({{ items.length }})</span>
    </h3>
    <ul class="divide-y divide-hairline/80">
      <li v-for="row in items" :key="row.id" class="space-y-2.5 py-3.5 first:pt-1 last:pb-1">
        <p class="font-medium wrap-anywhere">{{ row.name }}</p>
        <div class="flex flex-wrap gap-1.5">
          <UBadge color="neutral" variant="outline" class="tabular-nums">Version {{ row.version }}</UBadge>
          <UBadge color="neutral" variant="soft">{{ audienceLabels[row.audience] }}</UBadge>
          <UBadge v-if="row.acknowledged && acknowledge" color="success" variant="subtle">Gelesen</UBadge>
        </div>
        <p v-if="!downloadable(row)" class="text-xs text-muted-foreground">
          Kein Download für diese Freigabe verfügbar.
        </p>
        <UAlert
          v-if="!readOnly && removing === row.id && row.can_remove"
          color="error"
          variant="soft"
          role="alert"
          description="Freigabe im Kurs aufheben? Die Originaldatei bleibt erhalten."
        >
          <template #actions>
            <div class="flex flex-wrap gap-2">
              <UButton
                size="sm"
                color="error"
                variant="solid"
                class="rounded-full"
                :disabled="busy"
                @click="$emit('remove', row.id)"
              >
                Freigabe aufheben
              </UButton>
              <UButton
                size="sm"
                color="neutral"
                variant="ghost"
                class="rounded-full"
                :disabled="busy"
                @click="removing = ''"
              >
                Abbrechen
              </UButton>
            </div>
          </template>
        </UAlert>
        <div v-else class="flex flex-wrap gap-2">
          <UButton
            v-if="downloadable(row)"
            size="sm"
            color="primary"
            variant="soft"
            icon="i-lucide-download"
            class="rounded-full"
            :disabled="busy"
            :aria-label="row.name + ' herunterladen'"
            @click="$emit('download', row.id)"
          >
            Herunterladen
          </UButton>
          <UButton
            v-if="acknowledge && !row.acknowledged && downloadable(row)"
            size="sm"
            color="neutral"
            variant="outline"
            class="rounded-full"
            :disabled="busy"
            @click="$emit('ack', row.id)"
          >
            Als gelesen markieren
          </UButton>
          <UButton
            v-if="!readOnly && row.can_remove"
            size="sm"
            color="error"
            variant="ghost"
            icon="i-lucide-trash-2"
            class="rounded-full"
            :disabled="busy"
            :aria-label="'Freigabe für ' + row.name + ' aufheben'"
            @click="removing = row.id"
          >
            Entfernen
          </UButton>
        </div>
      </li>
    </ul>
  </section>
</template>
