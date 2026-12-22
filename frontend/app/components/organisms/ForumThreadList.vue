<script setup lang="ts">
import { CheckCircle2, LockKeyhole, Pin } from 'lucide-vue-next'
import { RouterLink, type LocationQueryRaw } from 'vue-router'
import SearchField from '~/components/atoms/SearchField.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import Badge from '~/components/ui/Badge.vue'
import Button from '~/components/ui/Button.vue'
import Card from '~/components/ui/Card.vue'
import Select from '~/components/ui/Select.vue'
import type { ForumContext, readForum } from '~/lib/forum'

defineProps<{
  categories: ForumContext['categories']
  list: Awaited<ReturnType<typeof readForum>>['list']
  unavailable: boolean
  moderator: boolean
  archive: boolean
  directory: LocationQueryRaw
}>()

const search = defineModel<string>('search', { required: true })
const category = defineModel<string>('category', { required: true })

defineEmits<{
  filter: []
  'toggle-archive': []
}>()
</script>

<template>
  <form class="flex flex-wrap gap-2" @submit.prevent="$emit('filter')">
    <SearchField
      v-model="search"
      class="min-w-40 flex-1"
      label="Themen suchen"
      placeholder="Themen suchen"
      maxlength="200"
    />
    <Select v-model="category" class="md:w-48" aria-label="Kategorie">
      <option value="">Alle Kategorien</option>
      <option v-for="c in categories" :key="c.id" :value="c.id">{{ c.label_de }}</option>
    </Select>
    <Button type="submit" variant="outline" shape="pill">Filtern</Button>
    <Button
      v-if="moderator"
      :variant="archive ? 'tinted' : 'secondary'"
      shape="pill"
      :aria-pressed="archive"
      @click="$emit('toggle-archive')"
      >{{ archive ? 'Archiv ausblenden' : 'Archiv einblenden' }}</Button
    >
  </form>
  <AsyncState
    v-if="!list.length"
    state="empty"
    :message="unavailable ? 'Kategorie nicht verfügbar.' : 'Keine Themen gefunden.'"
  />
  <RouterLink
    v-for="item in list"
    :key="item.id"
    class="block rounded-2xl focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-offset-2"
    :to="{ query: { ...directory, thread: item.id } }"
  >
    <Card :accent="item.archived ? 'slate' : 'blue'" interactive class="space-y-2 rounded-2xl p-4">
      <div class="flex flex-wrap items-center gap-2 text-sm text-muted-foreground">
        <Badge :variant="item.archived ? 'neutral' : 'tone'">{{ item.category_label_de }}</Badge>
        <Badge v-if="item.archived" variant="neutral">Archiviert</Badge>
        <Pin v-if="item.pinned" class="size-4 text-tone" aria-label="Angeheftet" />
        <LockKeyhole v-if="item.locked" class="size-4 text-muted-foreground" aria-label="Gesperrt" />
        <CheckCircle2 v-if="item.accepted_post_id" class="size-4 text-success" aria-label="Gelöst" />
      </div>
      <h3 class="font-display text-base font-semibold wrap-anywhere">{{ item.title }}</h3>
      <p class="text-sm text-muted-foreground tabular-nums">
        {{ item.owner_name || 'Mitglied' }} · {{ item.post_count }} Beiträge · Letzte Aktivität
        {{ new Date(item.updated_at).toLocaleString('de-DE') }}
      </p>
    </Card>
  </RouterLink>
</template>
