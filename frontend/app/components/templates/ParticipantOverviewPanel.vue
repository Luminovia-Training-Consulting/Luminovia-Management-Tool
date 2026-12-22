<script setup lang="ts">
import { computed } from 'vue'
import {
  BookOpen,
  Building2,
  CalendarDays,
  ClipboardList,
  FolderOpen,
  GraduationCap,
  HelpCircle,
  UserRound,
} from 'lucide-vue-next'
import AsyncState from '~/components/molecules/AsyncState.vue'
import Alert from '~/components/ui/Alert.vue'
import Badge from '~/components/ui/Badge.vue'
import Button from '~/components/ui/Button.vue'
import Card from '~/components/ui/Card.vue'
import { useCourseQuery } from '~/composables/useCourseQuery'
import { useInstallation } from '~/composables/useInstallation'
import { readLearning } from '~/lib/course-learning'
import { courseTime } from '~/lib/course-library'

const { capabilities } = useInstallation()
const { value, status, reload } = useCourseQuery(
  () => (capabilities.value?.lms ? 'participant-overview' : ''),
  (ctx) => readLearning(ctx, '', null, capabilities.value ?? undefined),
)

const totalSessions = computed(() =>
  (value.value?.items ?? []).reduce((sum, row) => sum + row.session_count, 0),
)
const elapsedSessions = computed(() =>
  (value.value?.items ?? []).reduce((sum, row) => sum + row.elapsed_session_count, 0),
)

const shortcuts = [
  { to: '/lms', label: 'Lernplattform', icon: GraduationCap },
  { to: '/calendar', label: 'Kalender', icon: CalendarDays },
  { to: '/files', label: 'Dateien', icon: FolderOpen },
  { to: '/help', label: 'Hilfe', icon: HelpCircle },
]
</script>

<template>
  <section aria-label="Mein Lernbereich" class="grid min-w-0 gap-4">
    <nav aria-label="Schnellzugriffe für Teilnehmende" class="flex flex-wrap gap-2">
      <Button v-for="item in shortcuts" :key="item.to" as-child variant="outline" size="sm">
        <NuxtLink :to="item.to">
          <component :is="item.icon" class="size-4" aria-hidden="true" />
          {{ item.label }}
        </NuxtLink>
      </Button>
    </nav>

    <Alert v-if="capabilities && !capabilities.lms" tone="info">
      Die Lernplattform ist für diese Installation derzeit deaktiviert. Kalender, Dateien und Hilfe bleiben
      verfügbar.
    </Alert>
    <template v-else-if="capabilities?.lms">
      <AsyncState v-if="value === undefined" :state="status" @retry="reload" />
      <Alert v-else-if="!value" tone="info">
        Die Lernplattform ist für diese Installation derzeit deaktiviert.
      </Alert>
      <template v-else>
        <div class="grid min-w-0 grid-cols-1 gap-3 sm:grid-cols-3" aria-label="Lernkennzahlen">
          <Card class="grid gap-1 p-4">
            <span class="text-xs font-medium text-muted-foreground">Aktive Kurse</span>
            <strong class="text-2xl font-semibold tabular-nums">{{ value.items.length }}</strong>
          </Card>
          <Card class="grid gap-1 p-4">
            <span class="text-xs font-medium text-muted-foreground">Vergangene Termine</span>
            <strong class="text-2xl font-semibold tabular-nums">{{ elapsedSessions }}</strong>
          </Card>
          <Card class="grid gap-1 p-4">
            <span class="text-xs font-medium text-muted-foreground">Termine gesamt</span>
            <strong class="text-2xl font-semibold tabular-nums">{{ totalSessions }}</strong>
          </Card>
        </div>

        <AsyncState
          v-if="!value.items.length"
          state="empty"
          message="Derzeit sind noch keine Kurse in deinem Lernbereich hinterlegt."
        />
        <div v-else class="grid min-w-0 gap-4 md:grid-cols-2 xl:grid-cols-3">
          <Card
            v-for="row in value.items"
            :key="row.id"
            class="flex min-w-0 flex-col gap-3 p-4 text-sm wrap-anywhere"
          >
            <div class="flex flex-wrap items-center gap-2">
              <Badge v-if="row.organisation_name" variant="secondary">
                <Building2 class="size-3.5" aria-hidden="true" />
                {{ row.organisation_name }}
              </Badge>
              <Badge :variant="row.lms_enabled ? 'success' : 'outline'">
                {{ row.lms_enabled ? 'LMS aktiv' : 'Basis' }}
              </Badge>
            </div>
            <div class="space-y-1">
              <h3 class="text-base font-semibold tracking-tight">{{ row.title }}</h3>
              <p v-if="row.instructor_names.length" class="flex items-center gap-1.5 text-muted-foreground">
                <UserRound class="size-3.5 shrink-0" aria-hidden="true" />
                <span>{{ row.instructor_names.join(', ') }}</span>
              </p>
              <p v-if="row.starts_at" class="flex items-center gap-1.5 text-xs text-muted-foreground">
                <CalendarDays class="size-3.5 shrink-0" aria-hidden="true" />
                <span>{{ courseTime(row.starts_at, row.time_zone) }} · {{ row.time_zone }}</span>
              </p>
            </div>
            <div v-if="row.lms_enabled" class="grid gap-1.5">
              <div class="flex items-center justify-between gap-2 text-xs text-muted-foreground">
                <span>Fortschritt</span>
                <span class="tabular-nums"
                  >{{ row.elapsed_session_count }} von {{ row.session_count }} Terminen</span
                >
              </div>
              <progress
                :value="row.elapsed_session_count"
                :max="Math.max(row.session_count, 1)"
                :aria-label="'Fortschritt ' + row.title"
                class="h-2 w-full overflow-hidden rounded-full bg-surface-muted [&::-moz-progress-bar]:rounded-full [&::-moz-progress-bar]:bg-primary [&::-webkit-progress-bar]:rounded-full [&::-webkit-progress-bar]:bg-surface-muted [&::-webkit-progress-value]:rounded-full [&::-webkit-progress-value]:bg-primary"
              />
            </div>
            <div class="mt-auto flex flex-wrap gap-2 pt-1">
              <Button v-if="row.lms_enabled" as-child size="sm">
                <NuxtLink :to="{ path: '/lms', query: { run: row.id } }">
                  <BookOpen class="size-4" aria-hidden="true" />
                  Unterricht
                </NuxtLink>
              </Button>
              <Button v-if="row.lms_enabled" as-child size="sm" variant="outline">
                <NuxtLink :to="{ path: '/lms', query: { run: row.id, section: 'assignments' } }">
                  <ClipboardList class="size-4" aria-hidden="true" />
                  Aufgaben
                </NuxtLink>
              </Button>
              <Button as-child size="sm" variant="outline">
                <NuxtLink :to="{ path: '/lms', query: { run: row.id, section: 'materials' } }">
                  <FolderOpen class="size-4" aria-hidden="true" />
                  Materialien
                </NuxtLink>
              </Button>
            </div>
          </Card>
        </div>
      </template>
    </template>
  </section>
</template>
