<script setup lang="ts">
import { Bookmark, BookmarkCheck, BriefcaseBusiness } from 'lucide-vue-next'
import AsyncState from '~/components/molecules/AsyncState.vue'
import InfiniteSentinel from '~/components/atoms/InfiniteSentinel.vue'
import JobRow from '~/components/molecules/JobRow.vue'
import Badge from '~/components/ui/Badge.vue'
import Button from '~/components/ui/Button.vue'
import type { JobCard, JobCursor, JobError } from '~/lib/jobs'

defineProps<{
  history: boolean
  items: JobCard[]
  selected?: string
  loading: boolean
  refreshing?: boolean
  failure?: JobError
  cursor: JobCursor | null
  bookmarkedIds?: ReadonlySet<string>
  showBookmarks?: boolean
}>()
const emit = defineEmits<{
  select: [id: string]
  retry: []
  loadMore: []
  toggleBookmark: [job: JobCard]
}>()
</script>
<template>
  <section class="min-w-0 space-y-4" :aria-label="history ? 'Aufträge mit Verlauf' : 'Offene Aufträge'">
    <header class="flex flex-wrap items-center justify-between gap-2">
      <h2 class="inline-flex items-center gap-2 font-display text-lg font-bold tracking-tight">
        <span class="grid size-8 place-items-center rounded-xl bg-calendar-mint/15 text-calendar-mint">
          <BriefcaseBusiness class="size-4" aria-hidden="true" />
        </span>
        {{ history ? 'Aufträge mit Verlauf' : 'Offene Aufträge' }}
      </h2>
      <div class="flex flex-wrap items-center gap-2">
        <Badge v-if="refreshing" variant="secondary" role="status">Wird aktualisiert …</Badge>
        <Badge v-if="items.length" variant="neutral" class="tabular-nums" aria-live="polite">
          {{ items.length }} geladen
        </Badge>
      </div>
    </header>
    <div v-if="items.length" role="list" class="grid gap-4 md:grid-cols-2 2xl:grid-cols-3">
      <div v-for="(item, index) in items" :key="item.id" role="listitem" class="flex min-w-0 flex-col gap-1">
        <ul role="presentation" class="contents">
          <JobRow
            :job="item"
            :index="index"
            :selected="selected === item.id"
            @select="emit('select', $event)"
          />
        </ul>
        <Button
          v-if="showBookmarks"
          type="button"
          variant="ghost"
          size="sm"
          shape="pill"
          class="h-7 gap-1 self-end px-2.5 text-xs"
          :class="bookmarkedIds?.has(item.id) ? 'text-primary' : 'text-muted-foreground'"
          :aria-pressed="Boolean(bookmarkedIds?.has(item.id))"
          :aria-label="
            bookmarkedIds?.has(item.id) ? `${item.title} aus Lesezeichen entfernen` : `${item.title} merken`
          "
          @click="emit('toggleBookmark', item)"
        >
          <BookmarkCheck v-if="bookmarkedIds?.has(item.id)" class="size-3.5" aria-hidden="true" />
          <Bookmark v-else class="size-3.5" aria-hidden="true" />
          {{ bookmarkedIds?.has(item.id) ? 'Gemerkt' : 'Merken' }}
        </Button>
      </div>
    </div>
    <AsyncState v-if="loading" state="loading" />
    <AsyncState v-else-if="failure" :state="failure" @retry="emit('retry')" />
    <AsyncState v-else-if="!items.length" state="empty" message="Keine passenden Aufträge gefunden." />
    <InfiniteSentinel v-else-if="cursor" @visible="emit('loadMore')" />
  </section>
</template>
