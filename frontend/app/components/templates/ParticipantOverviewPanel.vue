<script setup lang="ts">
import { computed, ref, shallowRef, watch } from 'vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import ProgressRing from '~/components/atoms/ProgressRing.vue'
import ParticipantInvitationList from '~/components/molecules/ParticipantInvitationList.vue'
import { useCourseQuery } from '~/composables/useCourseQuery'
import { useInstallation } from '~/composables/useInstallation'
import { usePortalAuth } from '~/composables/usePortalAuth'
import { useScopedRpc } from '~/composables/useScopedRpc'
import { useSessionRoles } from '~/composables/useSessionRoles'
import { readLearning } from '~/lib/course-learning'
import { courseTime } from '~/lib/course-library'
import { featureAccent } from '~/lib/feature-accents'
import { hasAdminAccess } from '~/lib/navigation'
import {
  acceptParticipantInvitation,
  readMyParticipantInvitations,
  type ParticipantInvitation,
} from '~/lib/participant-invitations'
import { hasProfileDocuments } from '~/lib/profile'
import { accessDenied } from '~/lib/scoped-rpc'
import { portalCardClass } from '~/lib/tones'

type Shortcut = { to: string; label: string; description: string; icon: string }

const { capabilities } = useInstallation()
const { session, permissions } = usePortalAuth()
const { roles, loaded: rolesLoaded } = useSessionRoles(() =>
  Boolean(capabilities.value && !capabilities.value.academy),
)
const isOperational = computed(
  () => hasAdminAccess(permissions.value) || (rolesLoaded.value && hasProfileDocuments(roles.value)),
)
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
    list.push({
      to: '/lms',
      label: 'Lernplattform',
      description: 'Kurse, Unterricht und Materialien öffnen',
      icon: 'i-lucide-graduation-cap',
    })
  }
  list.push(
    {
      to: '/my-reviews',
      label: 'Meine Bewertungen',
      description: 'Dozenten und Kurse bewerten',
      icon: 'i-lucide-star',
    },
    {
      to: '/calendar?scope=courses',
      label: 'Kalender',
      description: 'Kurstermine und Veranstaltungen ansehen',
      icon: 'i-lucide-calendar-days',
    },
    ...(isOperational.value
      ? [
          {
            to: '/files',
            label: 'Dateien',
            description: 'Freigegebene Unterlagen verwalten',
            icon: 'i-lucide-folder-open',
          },
        ]
      : []),
    {
      to: '/chat',
      label: 'Chats',
      description: 'Direktnachrichten und Kurschats',
      icon: 'i-lucide-messages-square',
    },
    ...(isOperational.value
      ? [
          {
            to: '/chats/forum',
            label: 'Forum',
            description: 'Fragen und Austausch mit der Gruppe',
            icon: 'i-lucide-message-square-text',
          },
          {
            to: '/assistance',
            label: 'Hilfe',
            description: 'Antworten und Support finden',
            icon: 'i-lucide-circle-help',
          },
        ]
      : []),
  )
  return list
})
</script>

<template>
  <section aria-label="Mein Lernbereich" class="grid min-w-0 gap-4">
    <nav aria-label="Schnellzugriffe für Teilnehmende" class="grid min-w-0 gap-3">
      <h3 class="text-sm font-semibold text-muted">Schnellzugriffe</h3>
      <div class="grid min-w-0 grid-cols-1 gap-2 sm:grid-cols-2 lg:grid-cols-3">
        <NuxtLink
          v-for="item in shortcuts"
          :key="item.to"
          :to="item.to"
          class="group flex min-w-0 items-start gap-3 rounded-xl border border-hairline bg-default p-3.5 text-left transition-colors hover:border-primary/40 hover:bg-surface-muted focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-primary"
        >
          <span
            class="grid size-9 shrink-0 place-items-center rounded-lg bg-primary/10 text-primary transition-colors group-hover:bg-primary group-hover:text-inverted"
          >
            <UIcon :name="item.icon" class="size-4" aria-hidden="true" />
          </span>
          <span class="grid min-w-0 flex-1 gap-0.5">
            <span class="flex items-center justify-between gap-2 text-sm font-semibold wrap-anywhere">
              <span>{{ item.label }}</span>
              <UIcon name="i-lucide-arrow-up-right" class="size-4 shrink-0 text-muted" aria-hidden="true" />
            </span>
            <span class="text-xs text-muted wrap-anywhere">{{ item.description }}</span>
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

    <UAlert
      v-if="capabilities && !capabilities.lms"
      color="info"
      variant="subtle"
      role="status"
      description="Die Lernplattform ist für diese Installation derzeit deaktiviert. Kalender, Dateien und Hilfe bleiben verfügbar."
    />
    <template v-else-if="capabilities?.lms">
      <AsyncState v-if="value === undefined" :state="status" variant="cards" :count="3" @retry="reload" />
      <UAlert
        v-else-if="!value"
        color="info"
        variant="subtle"
        role="status"
        description="Die Lernplattform ist für diese Installation derzeit deaktiviert."
      />
      <template v-else>
        <UCard
          :class="[portalCardClass({ accent: 'mint', surface: 'hero' }), 'min-w-0 rounded-3xl']"
          :ui="{ body: 'flex min-w-0 flex-wrap items-center justify-between gap-4 p-5 sm:p-6' }"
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
              <p v-if="primaryCourse" class="text-sm text-muted wrap-anywhere">
                Nächster Fokus: <strong class="text-default">{{ primaryCourse.title }}</strong>
                <template v-if="primaryCourse.starts_at">
                  · {{ courseTime(primaryCourse.starts_at, primaryCourse.time_zone) }}
                </template>
              </p>
            </div>
          </div>
          <div class="flex flex-wrap gap-2">
            <UButton
              v-if="primaryCourse"
              :to="{ path: '/lms', query: { run: primaryCourse.id } }"
              color="primary"
              variant="solid"
              size="sm"
              icon="i-lucide-book-open"
              class="rounded-full"
            >
              Weiterlernen
            </UButton>
            <UButton
              to="/lms"
              color="neutral"
              variant="outline"
              size="sm"
              icon="i-lucide-graduation-cap"
              class="rounded-full"
            >
              Alle Kurse
            </UButton>
          </div>
        </UCard>
        <div class="grid min-w-0 grid-cols-2 gap-3 sm:grid-cols-3" aria-label="Lernkennzahlen">
          <NuxtLink
            to="/lms"
            class="rounded-2xl focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-primary"
          >
            <UCard
              :class="portalCardClass({ accent: 'mint', surface: 'tile', interactive: true })"
              :ui="{ body: 'grid gap-1 p-4 sm:p-4' }"
            >
              <span class="text-xs font-medium text-muted">Aktive Kurse</span>
              <strong class="font-display text-3xl font-bold tracking-tight tabular-nums">{{
                value.items.length
              }}</strong>
            </UCard>
          </NuxtLink>
          <NuxtLink
            to="/calendar?scope=courses"
            class="rounded-2xl focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-primary"
          >
            <UCard
              :class="portalCardClass({ accent: 'blue', surface: 'tile', interactive: true })"
              :ui="{ body: 'grid gap-1 p-4 sm:p-4' }"
            >
              <span class="text-xs font-medium text-muted">Vergangene Termine</span>
              <strong class="font-display text-3xl font-bold tracking-tight tabular-nums">{{
                elapsedSessions
              }}</strong>
            </UCard>
          </NuxtLink>
          <NuxtLink
            to="/calendar?scope=courses"
            class="col-span-2 rounded-2xl focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-primary sm:col-span-1"
          >
            <UCard
              :class="portalCardClass({ accent: 'lilac', surface: 'tile', interactive: true })"
              :ui="{ body: 'grid gap-1 p-4 sm:p-4' }"
            >
              <span class="text-xs font-medium text-muted">Termine gesamt</span>
              <strong class="font-display text-3xl font-bold tracking-tight tabular-nums">{{
                totalSessions
              }}</strong>
            </UCard>
          </NuxtLink>
        </div>

        <AsyncState
          v-if="!value.items.length"
          state="empty"
          message="Derzeit sind noch keine Kurse in deinem Lernbereich hinterlegt."
        />
        <div v-else class="grid min-w-0 gap-4 md:grid-cols-2 xl:grid-cols-3">
          <UCard
            v-for="row in value.items"
            :key="row.id"
            :class="[
              portalCardClass({ accent: featureAccent(row.id).tone, interactive: true }),
              'flex min-w-0 flex-col rounded-2xl text-sm wrap-anywhere',
            ]"
            :ui="{ body: 'flex min-w-0 flex-1 flex-col gap-3 p-4 sm:p-4' }"
          >
            <div class="flex flex-wrap items-center gap-2">
              <UBadge v-if="row.organisation_name" color="neutral" variant="soft" icon="i-lucide-building-2">
                {{ row.organisation_name }}
              </UBadge>
              <UBadge
                :color="row.lms_enabled ? 'success' : 'neutral'"
                :variant="row.lms_enabled ? 'subtle' : 'outline'"
              >
                {{ row.lms_enabled ? 'LMS aktiv' : 'Basis' }}
              </UBadge>
            </div>
            <div class="space-y-1">
              <h3 class="font-display text-base font-semibold tracking-tight">{{ row.title }}</h3>
              <p v-if="row.instructor_names.length" class="flex items-center gap-1.5 text-muted">
                <UIcon name="i-lucide-user-round" class="size-3.5 shrink-0 text-tone" aria-hidden="true" />
                <span>{{ row.instructor_names.join(', ') }}</span>
              </p>
              <p v-if="row.starts_at" class="flex items-center gap-1.5 text-xs text-muted">
                <UIcon name="i-lucide-calendar-days" class="size-3.5 shrink-0 text-tone" aria-hidden="true" />
                <span>{{ courseTime(row.starts_at, row.time_zone) }} · {{ row.time_zone }}</span>
              </p>
            </div>
            <div v-if="row.lms_enabled" class="grid gap-1.5">
              <div class="flex items-center justify-between gap-2 text-xs text-muted">
                <span>Fortschritt</span>
                <span class="tabular-nums"
                  >{{ row.elapsed_session_count }} von {{ row.session_count }} Terminen</span
                >
              </div>
              <UProgress
                :model-value="row.elapsed_session_count"
                :max="Math.max(row.session_count, 1)"
                size="sm"
                :ui="{ base: 'bg-surface-muted', indicator: 'bg-tone' }"
                :aria-label="'Fortschritt ' + row.title"
              />
            </div>
            <div class="mt-auto flex flex-wrap gap-2 pt-1">
              <UButton
                v-if="row.lms_enabled"
                :to="{ path: '/lms', query: { run: row.id } }"
                color="primary"
                variant="solid"
                size="sm"
                icon="i-lucide-book-open"
                class="rounded-full"
              >
                Unterricht
              </UButton>
              <UButton
                v-if="row.lms_enabled"
                :to="{ path: '/lms', query: { run: row.id, section: 'assignments' } }"
                color="neutral"
                variant="outline"
                size="sm"
                icon="i-lucide-clipboard-list"
                class="rounded-full"
              >
                Aufgaben
              </UButton>
              <UButton
                :to="{ path: '/lms', query: { run: row.id, section: 'materials' } }"
                color="neutral"
                variant="outline"
                size="sm"
                icon="i-lucide-folder-open"
                class="rounded-full"
              >
                Materialien
              </UButton>
            </div>
          </UCard>
        </div>
      </template>
    </template>
  </section>
</template>
