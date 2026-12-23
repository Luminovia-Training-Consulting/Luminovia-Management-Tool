<script setup lang="ts">
import { computed, defineAsyncComponent } from 'vue'
import { useRoute } from '#app'
import {
  ArrowLeft,
  BookOpen,
  CalendarDays,
  ClipboardList,
  FolderOpen,
  Inbox,
  Puzzle,
  Star,
} from 'lucide-vue-next'
import { z } from 'zod'
import LearningDirectory from '~/components/templates/LearningDirectory.vue'
const CourseRoom = defineAsyncComponent(() => import('~/components/templates/CourseRoom.vue'))
const CourseReviews = defineAsyncComponent(() => import('~/components/templates/CourseReviews.vue'))
import PageHeader from '~/components/atoms/PageHeader.vue'
import Alert from '~/components/ui/Alert.vue'
import Button from '~/components/ui/Button.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import SectionNav, { type SectionNavItem } from '~/components/molecules/SectionNav.vue'
import { useInstallation } from '~/composables/useInstallation'

type LmsSection = 'teaching' | 'materials' | 'assignments' | 'submissions' | 'lti'

const { capabilities, state, refresh } = useInstallation()
const route = useRoute()
const run = computed(() => z.uuid().safeParse(route.query.run).data)
const section = computed<LmsSection>(() => {
  const raw = route.query.section
  if (raw === 'materials' || raw === 'assignments' || raw === 'submissions') return raw
  if (raw === 'lti' && capabilities.value?.lms) return 'lti'
  if (typeof route.query.assignment === 'string' && route.query.assignment) return 'assignments'
  return 'teaching'
})
const navItems = computed<SectionNavItem[]>(() => {
  const id = run.value
  if (!id) return []
  const items: SectionNavItem[] = [
    {
      key: 'all',
      label: 'Alle Kurse',
      to: '/lms',
      icon: ArrowLeft,
      tone: 'slate',
      current: false,
    },
    {
      key: 'teaching',
      label: 'Unterricht',
      to: { path: '/lms', query: { run: id } },
      icon: BookOpen,
      tone: 'mint',
      current: section.value === 'teaching',
    },
    {
      key: 'assignments',
      label: 'Aufgaben',
      to: { path: '/lms', query: { run: id, section: 'assignments' } },
      icon: ClipboardList,
      tone: 'peach',
      current: section.value === 'assignments',
    },
    {
      key: 'submissions',
      label: 'Abgaben',
      to: { path: '/lms', query: { run: id, section: 'submissions' } },
      icon: Inbox,
      tone: 'blue',
      current: section.value === 'submissions',
    },
    {
      key: 'materials',
      label: 'Materialien',
      to: { path: '/lms', query: { run: id, section: 'materials' } },
      icon: FolderOpen,
      tone: 'yellow',
      current: section.value === 'materials',
    },
  ]
  if (capabilities.value?.lms) {
    items.push({
      key: 'lti',
      label: 'Externe Tools',
      to: { path: '/lms', query: { run: id, section: 'lti' } },
      icon: Puzzle,
      tone: 'lilac',
      current: section.value === 'lti',
    })
  }
  return items
})
</script>
<template>
  <AsyncState v-if="!capabilities" :state="state === 'ready' ? 'loading' : state" @retry="refresh" />
  <CourseReviews v-else-if="route.query.view === 'reviews' && !capabilities.academy" />
  <section v-else class="mx-auto grid max-w-6xl gap-6">
    <PageHeader
      :level="2"
      accent="mint"
      title="Mein Lernbereich"
      description="Kurse, Unterricht, Aufgaben, Abgaben und Materialien an einem Ort."
    >
      <template #actions>
        <Button v-if="!capabilities.academy" as-child variant="accent" shape="pill">
          <NuxtLink to="/my-reviews">
            <Star class="size-4" aria-hidden="true" />
            Meine Bewertungen
          </NuxtLink>
        </Button>
        <Button v-else as-child variant="tinted" shape="pill">
          <NuxtLink to="/timetable">
            <CalendarDays class="size-4" aria-hidden="true" />
            Stundenplan
          </NuxtLink>
        </Button>
      </template>
    </PageHeader>
    <Alert v-if="!capabilities.writable" tone="info">Die Akademie befindet sich im Lesemodus.</Alert>
    <template v-if="run">
      <SectionNav label="Lernbereich" :items="navItems" />
      <CourseRoom
        :key="run + String(capabilities.writable) + String(capabilities.lms)"
        :installation="capabilities"
        :run="run"
        :teaching="section === 'teaching'"
        :section="section"
        :zone="null"
        company
        standalone
      />
    </template>
    <AsyncState v-else-if="route.query.run !== undefined" state="denied" />
    <LearningDirectory v-else :installation="capabilities" />
  </section>
</template>
