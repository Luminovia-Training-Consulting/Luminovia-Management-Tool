<script setup lang="ts">
import { Download, Trash2 } from 'lucide-vue-next'
import Badge from '~/components/ui/Badge.vue'
import Button from '~/components/ui/Button.vue'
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
    <h3 class="font-semibold">{{ title }} ({{ items.length }})</h3>
    <ul class="divide-y">
      <li v-for="row in items" :key="row.id" class="space-y-2 py-3">
        <p class="font-medium wrap-anywhere">{{ row.name }}</p>
        <div class="flex flex-wrap gap-1">
          <Badge variant="outline">Version {{ row.version }}</Badge>
          <Badge variant="secondary">{{ audienceLabels[row.audience] }}</Badge>
          <Badge v-if="row.acknowledged && acknowledge" variant="outline">Gelesen</Badge>
        </div>
        <p v-if="!downloadable(row)" class="text-xs text-muted-foreground">
          Kein Download für diese Freigabe verfügbar.
        </p>
        <div v-if="!readOnly && removing === row.id && row.can_remove" class="space-y-2">
          <p>Freigabe im Kurs aufheben? Die Originaldatei bleibt erhalten.</p>
          <div class="flex flex-wrap gap-2">
            <Button size="sm" variant="destructive" :disabled="busy" @click="$emit('remove', row.id)"
              >Freigabe aufheben</Button
            >
            <Button size="sm" variant="ghost" :disabled="busy" @click="removing = ''">Abbrechen</Button>
          </div>
        </div>
        <div v-else class="flex flex-wrap gap-2">
          <Button
            v-if="downloadable(row)"
            size="sm"
            variant="outline"
            :disabled="busy"
            :aria-label="row.name + ' herunterladen'"
            @click="$emit('download', row.id)"
            ><Download aria-hidden="true" />Herunterladen</Button
          >
          <Button
            v-if="acknowledge && !row.acknowledged && downloadable(row)"
            size="sm"
            variant="outline"
            :disabled="busy"
            @click="$emit('ack', row.id)"
            >Als gelesen markieren</Button
          >
          <Button
            v-if="!readOnly && row.can_remove"
            size="sm"
            variant="ghost"
            class="text-danger"
            :disabled="busy"
            :aria-label="'Freigabe für ' + row.name + ' aufheben'"
            @click="removing = row.id"
            ><Trash2 aria-hidden="true" />Entfernen</Button
          >
        </div>
      </li>
    </ul>
  </section>
</template>
