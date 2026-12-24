<script setup lang="ts">
import type { Component } from 'vue'
import { computed, ref, shallowRef, watch } from 'vue'
import {
  ArrowUpRight,
  BookOpen,
  Building2,
  CalendarDays,
  ClipboardList,
  FolderOpen,
  GraduationCap,
  HelpCircle,
  MessageSquareText,
  MessagesSquare,
  Star,
  UserRound,
} from 'lucide-vue-next'
import AsyncState from '~/components/molecules/AsyncState.vue'
import ProgressRing from '~/components/atoms/ProgressRing.vue'
import ParticipantInvitationList from '~/components/molecules/ParticipantInvitationList.vue'
import Alert from '~/components/ui/Alert.vue'
import Badge from '~/components/ui/Badge.vue'
import Button from '~/components/ui/Button.vue'
import Card from '~/components/ui/Card.vue'
import { useCourseQuery } from '~/composables/useCourseQuery'
import { useInstallation } from '~/composables/useInstallation'
import { usePortalAuth } from '~/composables/usePortalAuth'
import { useScopedRpc } from '~/composables/useScopedRpc'
import { readLearning } from '~/lib/course-learning'
import { courseTime } from '~/lib/course-library'
import { featureAccent } from '~/lib/feature-accents'
import {
  acceptParticipantInvitation,
  readMyParticipantInvitations,
  type ParticipantInvitation,
} from '~/lib/participant-invitations'
import { accessDenied } from '~/lib/scoped-rpc'

type Shortcut = { to: string; label: string; description: string; icon: Component }

const { capabilities } = useInstallation()
const { session } = usePortalAuth()
const { request } = useScopedRpc(() => Boolean(capabilities.value?.lms))
const { value, status, reload } = useCourseQuery(
  () => (capabilities.value?.lms ? 'participant-overview' : ''),
  (ctx) => readLearning(ctx, '', null, capabilities.value ?? undefined),
  { cacheKey: 'participant:overview' },
)

const invitations = shallowRef<ParticipantInvitation[]>([])
const inviteBusyId = ref('')
const inviteError = ref('')
const inviteNotice = ref('')
const inviteReload = ref(0)

watch(
  [request, () => capabilities.value?.lms, () => session.value?.user.id, inviteReload],
  async ([rpc, lms, userId], _, cleanup) => {
    inviteError.value = ''
    if (!rpc || !lms || !userId) {
      invitations.value = []
      return
    }
    let active = true
    cleanup(() => {
      active = false
    })
    try {
      const rows = await readMyParticipantInvitations(rpc)
      if (active) invitations.value = rows
    } catch (reason) {
      if (active && !accessDenied(reason)) {
        invitations.value = []
      }
    }
  },
  { immediate: true },
)

async function acceptInvite(invitation: ParticipantInvitation) {
  const rpc = request.value
  if (!rpc || inviteBusyId.value) return
  inviteBusyId.value = invitation.organisation_id
  inviteError.value = ''
  inviteNotice.value = ''
  try {
    await acceptParticipantInvitation(rpc, invitation)
    inviteNotice.value = `Einladung von ${invitation.organisation_name} wurde angenommen.`
    inviteReload.value++
    reload()
  } catch (reason) {
    inviteError.value = accessDenied(reason)
      ? 'Die Einladung ist nicht mehr gültig oder wurde bereits bearbeitet.'
      : 'Einladung konnte nicht bestätigt werden. Bitte versuche es erneut.'
  } finally {
    inviteBusyId.value = ''
  }
}

const totalSessions = computed(() =>
  (value.value?.items ?? []).reduce((sum, row) => sum + row.session_count, 0),
)
const elapsedSessions = computed(() =>
  (value.value?.items ?? []).reduce((sum, row) => sum + row.elapsed_session_count, 0),
)
const progressPercent = computed(() =>
  totalSessions.value > 0 ? Math.round((elapsedSessions.value / totalSessions.value) * 100) : 0,
)
const primaryCourse = computed(
  () =>
    (value.value?.items ?? []).find(
      (row) => row.lms_enabled && row.elapsed_session_count < row.session_count,
    ) ?? value.value?.items[0],
)

const shortcuts = computed<Shortcut[]>(() => {
  const list: Shortcut[] = []
  if (capabilities.value?.lms) {
    list.push(
      {
        to: '/lms',
        label: 'Lernplattform',
        description: 'Kurse, Unterricht und Materialien öffnen',
        icon: GraduationCap,
      },
      {
        to: '/my-reviews',
        label: 'Meine Bewertungen',
        description: 'Dozenten und Kurse bewerten',
        icon: Star,
      },
    )
  }
  list.push(
    {
      to: '/calendar?scope=courses',
      label: 'Kalender',
      description: 'Kurstermine und Veranstaltungen ansehen',
      icon: CalendarDays,
    },
    {
      to: '/files',
      label: 'Dateien',
      description: 'Freigegebene Unterlagen verwalten',
      icon: FolderOpen,
    },
    {
      to: '/chat',
      label: 'Chats',
      description: 'Direktnachrichten und Kurschats',
      icon: MessagesSquare,
    },
    {
      to: '/chats/forum',
      label: 'Forum',
      description: 'Fragen und Austausch mit der Gruppe',
      icon: MessageSquareText,
    },
    {
      to: '/assistance',
      label: 'Hilfe',
      description: 'Antworten und Support finden',
      icon: HelpCircle,
    },
  )
  return list
})
</script>

<template>
  <section aria-label="Mein Lernbereich" class="grid min-w-0 gap-4">
    <nav aria-label="Schnellzugriffe für Teilnehmende" class="grid min-w-0 gap-3">
      <h3 class="text-sm font-semibold text-muted-foreground">Schnellzugriffe</h3>
      <div class="grid min-w-0 grid-cols-1 gap-2 sm:grid-cols-2 lg:grid-cols-3">
        <NuxtLink
          v-for="item in shortcuts"
          :key="item.to"
          :to="item.to"
          class="group flex min-w-0 items-start gap-3 rounded-xl border border-hairline bg-card p-3.5 text-left transition-colors hover:border-primary/40 hover:bg-surface-muted focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
        >
          <span
            class="grid size-9 shrink-0 place-items-center rounded-lg bg-primary/10 text-primary transition-colors group-hover:bg-primary group-hover:text-primary-foreground"
          >
            <component :is="item.icon" class="size-4" aria-hidden="true" />
          </span>
          <span class="grid min-w-0 flex-1 gap-0.5">
            <span class="flex items-center justify-between gap-2 text-sm font-semibold wrap-anywhere">
              <span>{{ item.label }}</span>
              <ArrowUpRight class="size-4 shrink-0 text-muted-foreground" aria-hidden="true" />
            </span>
            <span class="text-xs text-muted-foreground wrap-anywhere">{{ item.description }}</span>
          </span>
        </NuxtLink>
      </div>
    </nav>

    <ParticipantInvitationList
      v-if="capabilities?.lms"
      :invitations="invitations"
      :busy-id="inviteBusyId"
      :error="inviteError"
      :notice="inviteNotice"
      @accept="acceptInvite"
    />

    <Alert v-if="capabilities && !capabilities.lms" tone="info">
      Die Lernplattform ist für diese Installation derzeit deaktiviert. Kalender, Dateien und Hilfe bleiben
      verfügbar.
    </Alert>
    <template v-else-if="capabilities?.lms">
      <AsyncState v-if="value === undefined" :state="status" variant="cards" :count="3" @retry="reload" />
      <Alert v-else-if="!value" tone="info">
        Die Lernplattform ist für diese Installation derzeit deaktiviert.
      </Alert>
      <template v-else>
        <Card
          accent="mint"
          surface="hero"
          class="flex min-w-0 flex-wrap items-center justify-between gap-4 rounded-3xl p-5 sm:p-6"
        >
          <div class="flex min-w-0 items-center gap-4">
            <ProgressRing
              :value="progressPercent"
              label="Gesamtfortschritt über alle Kurse"
              stroke-class="stroke-calendar-mint"
              size="lg"
            />
            <div class="grid min-w-0 gap-1">
              <p class="text-xs font-semibold uppercase tracking-wide text-tone">Dein Lernfortschritt</p>
              <h3 class="font-display text-xl font-semibold tracking-tight wrap-anywhere">
                {{
                  value.items.length
                    ? `${elapsedSessions} von ${totalSessions} Kursterminen absolviert`
                    : 'Bereit für deinen ersten Kurs'
                }}
              </h3>
              <p v-if="primaryCourse" class="text-sm text-muted-foreground wrap-anywhere">
                Nächster Fokus: <strong class="text-foreground">{{ primaryCourse.title }}</strong>
                <template v-if="primaryCourse.starts_at">
                  · {{ courseTime(primaryCourse.starts_at, primaryCourse.time_zone) }}
                </template>
              </p>
            </div>
          </div>
          <div class="flex flex-wrap gap-2">
            <Button v-if="primaryCourse" as-child shape="pill" size="sm">
              <NuxtLink :to="{ path: '/lms', query: { run: primaryCourse.id } }">
                <BookOpen class="size-4" aria-hidden="true" />
                Weiterlernen
              </NuxtLink>
            </Button>
            <Button as-child variant="outline" shape="pill" size="sm">
              <NuxtLink to="/lms">
                <GraduationCap class="size-4" aria-hidden="true" />
                Alle Kurse
              </NuxtLink>
            </Button>
          </div>
        </Card>
        <div class="grid min-w-0 grid-cols-2 gap-3 sm:grid-cols-3" aria-label="Lernkennzahlen">
          <NuxtLink
            to="/lms"
            class="rounded-2xl focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
          >
            <Card accent="mint" surface="tile" interactive class="grid gap-1 p-4">
              <span class="text-xs font-medium text-muted-foreground">Aktive Kurse</span>
              <strong class="font-display text-3xl font-bold tracking-tight tabular-nums">{{
                value.items.length
              }}</strong>
            </Card>
          </NuxtLink>
          <NuxtLink
            to="/calendar?scope=courses"
            class="rounded-2xl focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
          >
            <Card accent="blue" surface="tile" interactive class="grid gap-1 p-4">
              <span class="text-xs font-medium text-muted-foreground">Vergangene Termine</span>
              <strong class="font-display text-3xl font-bold tracking-tight tabular-nums">{{
                elapsedSessions
              }}</strong>
            </Card>
          </NuxtLink>
          <NuxtLink
            to="/calendar?scope=courses"
            class="col-span-2 rounded-2xl focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring sm:col-span-1"
          >
            <Card accent="lilac" surface="tile" interactive class="grid gap-1 p-4">
              <span class="text-xs font-medium text-muted-foreground">Termine gesamt</span>
              <strong class="font-display text-3xl font-bold tracking-tight tabular-nums">{{
                totalSessions
              }}</strong>
            </Card>
          </NuxtLink>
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
            :accent="featureAccent(row.id).tone"
            interactive
            class="flex min-w-0 flex-col gap-3 rounded-2xl p-4 text-sm wrap-anywhere"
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
              <h3 class="font-display text-base font-semibold tracking-tight">{{ row.title }}</h3>
              <p v-if="row.instructor_names.length" class="flex items-center gap-1.5 text-muted-foreground">
                <UserRound class="size-3.5 shrink-0 text-tone" aria-hidden="true" />
                <span>{{ row.instructor_names.join(', ') }}</span>
              </p>
              <p v-if="row.starts_at" class="flex items-center gap-1.5 text-xs text-muted-foreground">
                <CalendarDays class="size-3.5 shrink-0 text-tone" aria-hidden="true" />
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
                class="h-2 w-full overflow-hidden rounded-full bg-surface-muted [&::-moz-progress-bar]:rounded-full [&::-moz-progress-bar]:bg-tone [&::-webkit-progress-bar]:rounded-full [&::-webkit-progress-bar]:bg-surface-muted [&::-webkit-progress-value]:rounded-full [&::-webkit-progress-value]:bg-tone"
              />
            </div>
            <div class="mt-auto flex flex-wrap gap-2 pt-1">
              <Button v-if="row.lms_enabled" as-child size="sm" shape="pill">
                <NuxtLink :to="{ path: '/lms', query: { run: row.id } }">
                  <BookOpen class="size-4" aria-hidden="true" />
                  Unterricht
                </NuxtLink>
              </Button>
              <Button v-if="row.lms_enabled" as-child size="sm" variant="outline" shape="pill">
                <NuxtLink :to="{ path: '/lms', query: { run: row.id, section: 'assignments' } }">
                  <ClipboardList class="size-4" aria-hidden="true" />
                  Aufgaben
                </NuxtLink>
              </Button>
              <Button as-child size="sm" variant="outline" shape="pill">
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
