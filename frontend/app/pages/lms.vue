<script setup lang="ts">
import { computed } from 'vue'
import { useRoute } from '#app'
import { z } from 'zod'
import LearningDirectory from '~/components/templates/LearningDirectory.vue'
import CourseRoom from '~/components/templates/CourseRoom.vue'
import CourseReviews from '~/components/templates/CourseReviews.vue'
import PageTitle from '~/components/atoms/PageTitle.vue'
import Button from '~/components/ui/Button.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import { useInstallation } from '~/composables/useInstallation'
definePageMeta({ alias: ['/learning'] })
const { capabilities, state, refresh } = useInstallation()
const route = useRoute()
const run = computed(() => z.uuid().safeParse(route.query.run).data)
const materials = computed(() => route.query.section === 'materials')
</script>
<template>
  <AsyncState v-if="!capabilities" :state="state === 'ready' ? 'loading' : state" @retry="refresh" />
  <CourseReviews v-else-if="route.query.view === 'reviews' && !capabilities.academy" />
  <section v-else class="mx-auto grid max-w-6xl gap-5">
    <header class="flex flex-wrap items-center justify-between gap-2">
      <PageTitle title="Mein Lernbereich" :level="2" />
      <Button v-if="!capabilities.academy" as-child variant="outline"
        ><NuxtLink to="/my-reviews">Meine Bewertungen</NuxtLink></Button
      >
      <Button v-else as-child variant="outline"><NuxtLink to="/timetable">Stundenplan</NuxtLink></Button>
    </header>
    <p v-if="!capabilities.writable" role="status">Die Akademie befindet sich im Lesemodus.</p>
    <template v-if="run">
      <nav class="flex flex-wrap gap-2" aria-label="Lernbereich">
        <Button as-child variant="ghost"><NuxtLink to="/lms">Alle Kurse</NuxtLink></Button
        ><Button as-child :variant="materials ? 'outline' : 'default'"
          ><NuxtLink :to="{ path: '/lms', query: { run } }">Unterricht</NuxtLink></Button
        ><Button as-child :variant="materials ? 'default' : 'outline'"
          ><NuxtLink :to="{ path: '/lms', query: { run, section: 'materials' } }"
            >Materialien</NuxtLink
          ></Button
        >
      </nav>
      <CourseRoom
        :key="run + String(materials) + String(capabilities.writable) + String(capabilities.lms)"
        :installation="capabilities"
        :run="run"
        :teaching="!materials"
        :zone="null"
        company
        standalone
      />
    </template>
    <AsyncState v-else-if="route.query.run !== undefined" state="denied" />
    <LearningDirectory v-else :installation="capabilities" />
  </section>
</template>
