<script setup lang="ts">
import { computed } from 'vue'
import { useRoute } from '#app'
import { ArrowLeft, BookOpen, ClipboardList, FolderOpen, Inbox, Puzzle } from 'lucide-vue-next'
import { z } from 'zod'
import LearningDirectory from '~/components/templates/LearningDirectory.vue'
import CourseRoom from '~/components/templates/CourseRoom.vue'
import CourseReviews from '~/components/templates/CourseReviews.vue'
import PageTitle from '~/components/atoms/PageTitle.vue'
import Alert from '~/components/ui/Alert.vue'
import Button from '~/components/ui/Button.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import { useInstallation } from '~/composables/useInstallation'

type LmsSection = 'teaching' | 'materials' | 'assignments' | 'submissions' | 'lti'

const { capabilities, state, refresh } = useInstallation()
const route = useRoute()
const run = computed(() => z.uuid().safeParse(route.query.run).data)
const section = computed<LmsSection>(() => {
  const raw = route.query.section
  if (raw === 'materials' || raw === 'assignments' || raw === 'submissions') return raw
  if (raw === 'lti' && capabilities.value?.lms) return 'lti'
  return 'teaching'
})
const tabs = computed(() => {
  const id = run.value
  if (!id) return []
  const items: Array<{
    key: LmsSection
    label: string
    to: { path: string; query: Record<string, string> }
    icon: typeof BookOpen
  }> = [
    { key: 'teaching', label: 'Unterricht', to: { path: '/lms', query: { run: id } }, icon: BookOpen },
    {
      key: 'assignments',
      label: 'Aufgaben',
      to: { path: '/lms', query: { run: id, section: 'assignments' } },
      icon: ClipboardList,
    },
    {
      key: 'submissions',
      label: 'Abgaben',
      to: { path: '/lms', query: { run: id, section: 'submissions' } },
      icon: Inbox,
    },
    {
      key: 'materials',
      label: 'Materialien',
      to: { path: '/lms', query: { run: id, section: 'materials' } },
      icon: FolderOpen,
    },
  ]
  if (capabilities.value?.lms) {
    items.push({
      key: 'lti',
      label: 'Externe Tools',
      to: { path: '/lms', query: { run: id, section: 'lti' } },
      icon: Puzzle,
    })
  }
  return items
})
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
    <Alert v-if="!capabilities.writable" tone="info">Die Akademie befindet sich im Lesemodus.</Alert>
    <template v-if="run">
      <nav
        class="inline-flex max-w-full flex-wrap items-center gap-1 rounded-xl border border-hairline bg-surface-muted p-1"
        aria-label="Lernbereich"
      >
        <Button as-child variant="ghost" size="sm">
          <NuxtLink to="/lms"><ArrowLeft class="size-4" aria-hidden="true" />Alle Kurse</NuxtLink>
        </Button>
        <Button
          v-for="tab in tabs"
          :key="tab.key"
          as-child
          size="sm"
          :variant="section === tab.key ? 'default' : 'ghost'"
          :aria-current="section === tab.key ? 'page' : undefined"
        >
          <NuxtLink :to="tab.to">
            <component :is="tab.icon" class="size-4" aria-hidden="true" />
            {{ tab.label }}
          </NuxtLink>
        </Button>
      </nav>
      <CourseRoom
        :key="run + section + String(capabilities.writable) + String(capabilities.lms)"
        :installation="capabilities"
        :run="run"
        :teaching="section === 'teaching'"
        :section="section === 'teaching' ? undefined : section"
        :zone="null"
        company
        standalone
      />
    </template>
    <AsyncState v-else-if="route.query.run !== undefined" state="denied" />
    <LearningDirectory v-else :installation="capabilities" />
  </section>
</template>
