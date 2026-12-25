<script setup lang="ts">
import { computed } from 'vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import { meetingHref } from '~/lib/agenda-command'
import { preparationIds, checklist, type Lesson, type TeachingDay, type PreparationId } from '~/lib/dashboard'
import { getDateTimeFormatter } from '~/lib/format-cache'
import { portalCardClass } from '~/lib/tones'
const props = withDefaults(
  defineProps<{ day: TeachingDay; disabled: boolean; downloading: boolean; lms?: boolean }>(),
  {
    lms: true,
  },
)
defineEmits<{
  change: [lesson: Lesson, item: PreparationId, done: boolean]
  download: [lesson: Lesson, kind: 'document' | 'resource', id: string]
}>()
const format = computed(() =>
  getDateTimeFormatter('de-DE', {
    timeZone: props.day.time_zone,
    hour: '2-digit',
    minute: '2-digit',
    timeZoneName: 'shortOffset',
  }),
)
const lessons = computed(() =>
  props.day.sessions.map((session) => ({
    session,
    link: session.delivery_type === 'online' ? meetingHref(session.location) : undefined,
  })),
)
</script>
<template>
  <UCard :class="portalCardClass({ accent: 'mint' })" :ui="{ body: 'grid min-w-0 gap-4 p-5' }">
    <header class="flex flex-wrap items-center justify-between gap-2">
      <h2 class="flex items-center gap-2 text-lg font-semibold">
        <span class="grid size-9 place-items-center rounded-full bg-calendar-mint/15"
          ><UIcon
            name="i-lucide-clipboard-check"
            class="size-5 text-calendar-mint"
            aria-hidden="true" /></span
        >Unterricht heute
      </h2>
      <div class="flex flex-wrap items-center gap-2">
        <slot name="header-actions" />
        <span class="text-xs text-muted">{{ day.time_zone }}</span>
      </div>
    </header>
    <AsyncState
      v-if="!lessons.length"
      state="empty"
      icon="i-lucide-calendar-check"
      title="Unterrichtsfreier Tag"
      message="Heute sind keine Unterrichtstermine eingetragen."
    >
      <template #actions>
        <UButton
          to="/calendar"
          color="primary"
          variant="soft"
          size="sm"
          icon="i-lucide-calendar-days"
          class="rounded-full"
          >Kalender öffnen</UButton
        >
        <UButton
          to="/orders"
          color="neutral"
          variant="outline"
          size="sm"
          icon="i-lucide-briefcase"
          class="rounded-full"
          >Aufträge prüfen</UButton
        >
        <UButton
          v-if="lms"
          to="/delivery"
          color="neutral"
          variant="outline"
          size="sm"
          icon="i-lucide-book-marked"
          class="rounded-full"
          >Klassenbuch</UButton
        >
      </template>
    </AsyncState>
    <article
      v-for="{ session, link } in lessons"
      :key="session.id"
      class="grid min-w-0 gap-3 border-t pt-4 text-sm"
    >
      <div class="flex flex-wrap items-start justify-between gap-3">
        <div class="grid min-w-0 gap-1">
          <p class="text-xs text-muted">
            <time :datetime="session.starts_at">{{ format.format(new Date(session.starts_at)) }}</time> –
            <time :datetime="session.ends_at">{{ format.format(new Date(session.ends_at)) }}</time>
          </p>
          <h3 class="font-semibold wrap-anywhere">{{ session.title }}</h3>
          <p v-if="session.customer_name" class="text-muted wrap-anywhere">
            {{ session.customer_name }}
          </p>
        </div>
        <UButton
          v-if="link"
          :href="link"
          target="_blank"
          rel="noopener noreferrer"
          referrerpolicy="no-referrer"
          external
          size="sm"
          color="primary"
          variant="solid"
          trailing-icon="i-lucide-external-link"
          >Zum Meeting</UButton
        >
        <UBadge v-else-if="session.delivery_type === 'online'" color="neutral" variant="soft"
          >Online · Link ausstehend</UBadge
        >
        <p v-else class="wrap-anywhere">{{ session.location || 'Ort noch offen' }}</p>
      </div>
      <address
        v-if="session.course_contact"
        class="flex flex-wrap gap-x-3 text-muted not-italic wrap-anywhere"
      >
        <strong>{{ session.course_contact.name }}</strong><span>{{ session.course_contact.email }}</span
        ><span>{{ session.course_contact.phone }}</span>
      </address>
      <fieldset class="rounded-lg bg-muted/50 px-3 py-1">
        <legend class="sr-only">Meine Vorbereitung für {{ session.title }}</legend>
        <div class="flex flex-wrap gap-x-5">
          <UCheckbox
            v-for="item in preparationIds"
            :key="item"
            :model-value="session.preparation[item]"
            :label="checklist[item]"
            :disabled="disabled"
            @update:model-value="$emit('change', session, item, $event === true)"
          />
        </div>
      </fieldset>
      <div v-if="session.documents.length || session.course_resources.length" class="flex flex-wrap gap-2">
        <UButton
          v-for="doc in session.documents"
          :key="doc.id"
          size="sm"
          color="neutral"
          variant="outline"
          icon="i-lucide-file-down"
          class="max-w-full text-left whitespace-normal wrap-anywhere"
          :disabled="downloading"
          @click="$emit('download', session, 'document', doc.id)"
          >{{ doc.name }}</UButton
        >
        <UButton
          v-for="file in session.course_resources"
          :key="file.id"
          size="sm"
          color="neutral"
          variant="outline"
          icon="i-lucide-file-down"
          class="max-w-full text-left whitespace-normal wrap-anywhere"
          :disabled="downloading"
          @click="$emit('download', session, 'resource', file.id)"
          >{{ file.name }}</UButton
        >
      </div>
      <div class="flex flex-wrap items-center gap-2">
        <UButton
          v-if="session.course_run_id && lms"
          :to="{ path: '/lms', query: { run: session.course_run_id } }"
          color="primary"
          variant="subtle"
          size="sm"
          class="rounded-full"
          icon="i-lucide-graduation-cap"
          >Kursraum / LMS</UButton
        >
        <UButton
          v-if="lms"
          :to="{ path: '/delivery', query: { log: session.id } }"
          color="neutral"
          variant="outline"
          size="sm"
          class="rounded-full"
          icon="i-lucide-book-marked"
          >Klassenbuch</UButton
        >
        <UButton
          :to="{ path: '/orders', query: { job: session.job_id } }"
          color="neutral"
          variant="outline"
          size="sm"
          >Auftrag und Dateien</UButton
        >
        <UButton
          v-if="session.course_run_id"
          :to="{ path: '/courses', query: { run: session.course_run_id, view: 'course' } }"
          color="neutral"
          variant="outline"
          size="sm"
          >Kursdetails</UButton
        >
        <UButton
          v-if="session.course_run_id && session.shared_preparation?.total"
          :to="{ path: '/readiness', query: { run: session.course_run_id } }"
          color="primary"
          variant="link"
          size="sm"
          >Gemeinsame Vorbereitung · {{ session.shared_preparation.done }} von
          {{ session.shared_preparation.total }}</UButton
        >
      </div>
    </article>
    <slot />
  </UCard>
</template>
