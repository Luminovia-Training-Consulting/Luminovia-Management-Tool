<script setup lang="ts">
import { computed, defineAsyncComponent } from 'vue'
import { useRoute, useRouter } from '#imports'
import { z } from 'zod'
import LearningDirectory from '~/components/templates/LearningDirectory.vue'
const CourseRoom = defineAsyncComponent(() => import('~/components/templates/CourseRoom.vue'))
const CourseReviews = defineAsyncComponent(() => import('~/components/templates/CourseReviews.vue'))
const LearningProgrammesPanel = defineAsyncComponent(
  () => import('~/components/templates/LearningProgrammesPanel.vue'),
)
import PageHeader from '~/components/atoms/PageHeader.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import SectionNav, { type SectionNavItem } from '~/components/molecules/SectionNav.vue'
import { useInstallation } from '~/composables/useInstallation'

type LmsSection = 'teaching' | 'materials' | 'assignments' | 'submissions' | 'exams' | 'enrolments' | 'lti'

const props = defineProps<{ programsView?: boolean }>()
const { capabilities, state, refresh } = useInstallation()
const route = useRoute()
const router = useRouter()
const run = computed(() => z.uuid().safeParse(route.query.run).data)
const showProgrammes = computed(
  () =>
    !run.value &&
    Boolean(
      props.programsView ||
      route.path === '/lms/programs' ||
      route.path === '/lms/programmes' ||
      route.query.view === 'programmes',
    ),
)
const section = computed<LmsSection>(() => {
  const raw = route.query.section
  if (
    raw === 'materials' ||
    raw === 'assignments' ||
    raw === 'submissions' ||
    raw === 'exams' ||
    raw === 'enrolments'
  ) {
    return raw
  }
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
      icon: 'i-lucide-arrow-left',
      tone: 'slate',
      current: false,
    },
    {
      key: 'teaching',
      label: 'Unterricht',
      to: { path: '/lms', query: { run: id } },
      icon: 'i-lucide-book-open',
      tone: 'mint',
      current: section.value === 'teaching',
    },
    {
      key: 'assignments',
      label: 'Aufgaben',
      to: { path: '/lms', query: { run: id, section: 'assignments' } },
      icon: 'i-lucide-clipboard-list',
      tone: 'peach',
      current: section.value === 'assignments',
    },
    {
      key: 'submissions',
      label: 'Abgaben',
      to: { path: '/lms', query: { run: id, section: 'submissions' } },
      icon: 'i-lucide-inbox',
      tone: 'blue',
      current: section.value === 'submissions',
    },
    {
      key: 'exams',
      label: 'Prüfungen',
      to: { path: '/lms', query: { run: id, section: 'exams' } },
      icon: 'i-lucide-file-check-2',
      tone: 'pink',
      current: section.value === 'exams',
    },
    {
      key: 'enrolments',
      label: 'Teilnehmende',
      to: { path: '/lms', query: { run: id, section: 'enrolments' } },
      icon: 'i-lucide-users',
      tone: 'sky',
      current: section.value === 'enrolments',
    },
    {
      key: 'materials',
      label: 'Materialien',
      to: { path: '/lms', query: { run: id, section: 'materials' } },
      icon: 'i-lucide-folder-open',
      tone: 'yellow',
      current: section.value === 'materials',
    },
  ]
  if (capabilities.value?.lms) {
    items.push({
      key: 'lti',
      label: 'Externe Tools',
      to: { path: '/lms', query: { run: id, section: 'lti' } },
      icon: 'i-lucide-puzzle',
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
  <section v-else-if="!capabilities.lms" class="mx-auto grid max-w-6xl gap-6">
    <PageHeader
      :level="2"
      accent="mint"
      title="Mein Lernbereich"
      description="Die Lernplattform ist für diese Installation derzeit deaktiviert."
    />
    <AsyncState state="denied" message="Die Lernplattform ist für diese Installation derzeit deaktiviert." />
  </section>
  <section v-else class="mx-auto grid max-w-6xl gap-6">
    <PageHeader
      :level="2"
      accent="mint"
      title="Mein Lernbereich"
      description="Kurse, Unterricht, Aufgaben, Abgaben und Materialien an einem Ort."
    >
      <template #actions>
        <UButton
          :to="showProgrammes ? '/lms' : '/lms/programs'"
          color="neutral"
          variant="outline"
          :icon="showProgrammes ? 'i-lucide-arrow-left' : 'i-lucide-route'"
          class="rounded-full"
        >
          {{ showProgrammes ? 'Alle Kurse' : 'Lernpfade' }}
        </UButton>
        <UButton
          v-if="!capabilities.academy"
          to="/my-reviews"
          color="neutral"
          variant="outline"
          icon="i-lucide-star"
          class="rounded-full border-calendar-peach/55 bg-calendar-peach/10 text-calendar-peach hover:border-calendar-peach hover:bg-calendar-peach/20"
        >
          Meine Bewertungen
        </UButton>
        <UButton
          v-else
          to="/timetable"
          color="primary"
          variant="soft"
          icon="i-lucide-calendar-days"
          class="rounded-full"
        >
          Stundenplan
        </UButton>
      </template>
    </PageHeader>
    <UAlert
      v-if="!capabilities.writable"
      color="info"
      variant="soft"
      role="status"
      description="Die Akademie befindet sich im Lesemodus."
    />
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
    <LearningProgrammesPanel
      v-else-if="showProgrammes"
      @open-course="(id) => router.push({ path: '/lms', query: { run: id } })"
    />
    <AsyncState v-else-if="route.query.run !== undefined" state="denied" />
    <LearningDirectory v-else :installation="capabilities" />
  </section>
</template>
