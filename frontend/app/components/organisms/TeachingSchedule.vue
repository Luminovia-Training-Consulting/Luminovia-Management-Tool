<script setup lang="ts">
import { BookMarked, ClipboardCheck, ExternalLink, FileDown, GraduationCap } from 'lucide-vue-next'
import { computed } from 'vue'
import { preparationIds, checklist, type Lesson, type TeachingDay, type PreparationId } from '~/lib/dashboard'
import { meetingHref } from '~/lib/agenda-command'
import { getDateTimeFormatter } from '~/lib/format-cache'
import Checkbox from '~/components/ui/Checkbox.vue'
import Button from '~/components/ui/Button.vue'
import Card from '~/components/ui/Card.vue'
import Badge from '~/components/ui/Badge.vue'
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
  <Card accent="mint" class="grid min-w-0 gap-4 rounded-2xl">
    <header class="flex flex-wrap items-center justify-between gap-2">
      <h2 class="flex items-center gap-2 text-lg font-semibold">
        <span class="grid size-9 place-items-center rounded-full bg-calendar-mint/15"
          ><ClipboardCheck class="size-5 text-calendar-mint" aria-hidden="true" /></span
        >Unterricht heute
      </h2>
      <div class="flex flex-wrap items-center gap-2">
        <slot name="header-actions" />
        <span class="text-xs text-muted-foreground">{{ day.time_zone }}</span>
      </div>
    </header>
    <p v-if="!lessons.length" class="text-sm text-muted-foreground">
      Heute sind keine Unterrichtstermine eingetragen.
    </p>
    <article
      v-for="{ session, link } in lessons"
      :key="session.id"
      class="grid min-w-0 gap-3 border-t pt-4 text-sm"
    >
      <div class="flex flex-wrap items-start justify-between gap-3">
        <div class="grid min-w-0 gap-1">
          <p class="text-xs text-muted-foreground">
            <time :datetime="session.starts_at">{{ format.format(new Date(session.starts_at)) }}</time> –
            <time :datetime="session.ends_at">{{ format.format(new Date(session.ends_at)) }}</time>
          </p>
          <h3 class="font-semibold wrap-anywhere">{{ session.title }}</h3>
          <p v-if="session.customer_name" class="text-muted-foreground wrap-anywhere">
            {{ session.customer_name }}
          </p>
        </div>
        <Button v-if="link" as-child size="sm"
          ><a :href="link" target="_blank" rel="noopener noreferrer" referrerpolicy="no-referrer"
            >Zum Meeting <ExternalLink aria-hidden="true" /></a
        ></Button>
        <Badge v-else-if="session.delivery_type === 'online'" variant="secondary"
          >Online · Link ausstehend</Badge
        >
        <p v-else class="wrap-anywhere">{{ session.location || 'Ort noch offen' }}</p>
      </div>
      <address
        v-if="session.course_contact"
        class="flex flex-wrap gap-x-3 text-muted-foreground not-italic wrap-anywhere"
      >
        <strong>{{ session.course_contact.name }}</strong><span>{{ session.course_contact.email }}</span
        ><span>{{ session.course_contact.phone }}</span>
      </address>
      <fieldset class="rounded-lg bg-muted/50 px-3 py-1">
        <legend class="sr-only">Meine Vorbereitung für {{ session.title }}</legend>
        <div class="flex flex-wrap gap-x-5">
          <Checkbox
            v-for="item in preparationIds"
            :key="item"
            :model-value="session.preparation[item]"
            :disabled="disabled"
            @update:model-value="$emit('change', session, item, $event)"
            >{{ checklist[item] }}</Checkbox
          >
        </div>
      </fieldset>
      <div v-if="session.documents.length || session.course_resources.length" class="flex flex-wrap gap-2">
        <Button
          v-for="doc in session.documents"
          :key="doc.id"
          size="sm"
          variant="outline"
          class="max-w-full text-left whitespace-normal wrap-anywhere"
          :disabled="downloading"
          @click="$emit('download', session, 'document', doc.id)"
          ><FileDown aria-hidden="true" class="shrink-0" />{{ doc.name }}</Button
        >
        <Button
          v-for="file in session.course_resources"
          :key="file.id"
          size="sm"
          variant="outline"
          class="max-w-full text-left whitespace-normal wrap-anywhere"
          :disabled="downloading"
          @click="$emit('download', session, 'resource', file.id)"
          ><FileDown aria-hidden="true" class="shrink-0" />{{ file.name }}</Button
        >
      </div>
      <div class="flex flex-wrap items-center gap-2">
        <Button v-if="session.course_run_id && lms" as-child variant="tinted" size="sm" shape="pill"
          ><NuxtLink :to="{ path: '/lms', query: { run: session.course_run_id } }"
            ><GraduationCap aria-hidden="true" />Kursraum / LMS</NuxtLink
          ></Button
        >
        <Button v-if="lms" as-child variant="outline" size="sm" shape="pill"
          ><NuxtLink :to="{ path: '/delivery', query: { log: session.id } }"
            ><BookMarked aria-hidden="true" />Klassenbuch</NuxtLink
          ></Button
        >
        <Button as-child variant="outline" size="sm"
          ><NuxtLink :to="{ path: '/orders', query: { job: session.job_id } }"
            >Auftrag und Dateien</NuxtLink
          ></Button
        >
        <Button as-child v-if="session.course_run_id" variant="outline" size="sm"
          ><NuxtLink :to="{ path: '/courses', query: { run: session.course_run_id, view: 'course' } }"
            >Kursdetails</NuxtLink
          ></Button
        >
        <Button
          as-child
          v-if="session.course_run_id && session.shared_preparation?.total"
          variant="link"
          size="sm"
        >
          <NuxtLink :to="{ path: '/readiness', query: { run: session.course_run_id } }"
            >Gemeinsame Vorbereitung · {{ session.shared_preparation.done }} von
            {{ session.shared_preparation.total }}</NuxtLink
          >
        </Button>
      </div>
    </article>
    <slot />
  </Card>
</template>
