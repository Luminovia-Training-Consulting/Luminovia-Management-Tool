<script setup lang="ts">
import SearchField from '~/components/atoms/SearchField.vue'
import type { FavouriteKind, FavouriteOrganisation } from '~/lib/job-insights'
import type { ProfileTopic } from '~/lib/profile'

defineProps<{
  filteredTopics: ProfileTopic[]
  topicsLoading: boolean
  topicsError: string
  starredTopicIds: ReadonlySet<string>
  organisations: FavouriteOrganisation[]
  orgsSearching: boolean
  starredOrgIds: ReadonlySet<string>
  favouritesFull: boolean
  busyKey: string
  bulkBusy: boolean
}>()

const topicSearch = defineModel<string>('topicSearch', { required: true })
const orgSearch = defineModel<string>('orgSearch', { required: true })

const emit = defineEmits<{
  setFavourite: [kind: FavouriteKind, id: string, enabled: boolean, label: string]
}>()
</script>

<template>
  <section class="grid min-w-0 gap-3" aria-label="Themen favorisieren">
    <div class="grid gap-1">
      <h3 class="font-display text-sm font-semibold">Themen hinzufügen oder entfernen</h3>
      <p class="text-xs text-muted-foreground">
        Lieblingsthemen werden in deinen Empfehlungen bevorzugt angezeigt.
      </p>
    </div>
    <SearchField v-model="topicSearch" label="Themen suchen" placeholder="Thema suchen …" maxlength="100" />
    <UAlert v-if="topicsError" color="warning" variant="subtle" role="status" :description="topicsError" />
    <p v-else-if="topicsLoading" class="text-xs text-muted-foreground" role="status">
      Themen werden geladen …
    </p>
    <UEmpty
      v-else-if="!filteredTopics.length"
      icon="i-lucide-tag"
      title="Keine Themen gefunden"
      description="Passe deinen Suchbegriff an, um Themen als Favorit zu markieren."
    />
    <ul v-else class="grid min-w-0 gap-2 sm:grid-cols-2">
      <li v-for="topic in filteredTopics" :key="topic.id">
        <div
          class="flex flex-wrap items-center justify-between gap-2 rounded-2xl border border-hairline bg-card px-4 py-3"
        >
          <span class="flex min-w-0 flex-1 items-center gap-2 text-sm font-medium wrap-anywhere">
            <UIcon name="i-lucide-tag" class="size-4 shrink-0 text-muted-foreground" aria-hidden="true" />
            <span class="truncate">{{ topic.label_de || topic.label_en }}</span>
          </span>
          <UButton
            class="shrink-0 rounded-full"
            :color="starredTopicIds.has(topic.id) ? 'primary' : 'neutral'"
            :variant="starredTopicIds.has(topic.id) ? 'solid' : 'outline'"
            size="sm"
            :aria-pressed="starredTopicIds.has(topic.id)"
            :disabled="
              bulkBusy ||
              busyKey === `topic:${topic.id}` ||
              (!starredTopicIds.has(topic.id) && favouritesFull)
            "
            @click="
              emit(
                'setFavourite',
                'topic',
                topic.id,
                !starredTopicIds.has(topic.id),
                topic.label_de || topic.label_en,
              )
            "
          >
            <UIcon
              name="i-lucide-star"
              :class="starredTopicIds.has(topic.id) ? 'size-4 fill-current' : 'size-4'"
              aria-hidden="true"
            />
            {{ starredTopicIds.has(topic.id) ? 'Entfernen' : 'Favorisieren' }}
          </UButton>
        </div>
      </li>
    </ul>
  </section>

  <section class="grid min-w-0 gap-3" aria-label="Unternehmen favorisieren">
    <div class="grid gap-1">
      <h3 class="font-display text-sm font-semibold">Unternehmen hinzufügen oder entfernen</h3>
      <p class="text-xs text-muted-foreground">
        Lieblingsunternehmen erhalten in deinen Empfehlungen eine höhere Priorität.
      </p>
    </div>
    <SearchField
      v-model="orgSearch"
      label="Unternehmen suchen"
      placeholder="Unternehmen suchen …"
      maxlength="100"
    />
    <p v-if="orgsSearching" class="text-xs text-muted-foreground" role="status">
      Unternehmen werden aktualisiert …
    </p>
    <UEmpty
      v-else-if="!organisations.length"
      icon="i-lucide-building-2"
      title="Keine Unternehmen gefunden"
      description="Passe deinen Suchbegriff an, um sichtbare Unternehmen als Favorit zu markieren."
    />
    <ul v-else class="grid min-w-0 gap-2 sm:grid-cols-2">
      <li v-for="org in organisations" :key="org.id">
        <div
          class="flex flex-wrap items-center justify-between gap-2 rounded-2xl border border-hairline bg-card px-4 py-3"
        >
          <span class="flex min-w-0 flex-1 items-center gap-2 text-sm font-medium wrap-anywhere">
            <UIcon
              name="i-lucide-building-2"
              class="size-4 shrink-0 text-muted-foreground"
              aria-hidden="true"
            />
            <span class="truncate">{{ org.label }}</span>
          </span>
          <UButton
            class="shrink-0 rounded-full"
            :color="starredOrgIds.has(org.id) ? 'primary' : 'neutral'"
            :variant="starredOrgIds.has(org.id) ? 'solid' : 'outline'"
            size="sm"
            :aria-pressed="starredOrgIds.has(org.id)"
            :disabled="
              bulkBusy ||
              busyKey === `organisation:${org.id}` ||
              (!starredOrgIds.has(org.id) && favouritesFull)
            "
            @click="emit('setFavourite', 'organisation', org.id, !starredOrgIds.has(org.id), org.label)"
          >
            <UIcon
              name="i-lucide-star"
              :class="starredOrgIds.has(org.id) ? 'size-4 fill-current' : 'size-4'"
              aria-hidden="true"
            />
            {{ starredOrgIds.has(org.id) ? 'Entfernen' : 'Favorisieren' }}
          </UButton>
        </div>
      </li>
    </ul>
  </section>
</template>
