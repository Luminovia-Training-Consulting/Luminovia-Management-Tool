<script setup lang="ts">
import { shallowRef, watch } from 'vue'
import { useRuntimeConfig } from '#imports'
import AcademyOperations from '~/components/templates/AcademyOperations.vue'
import AcademyAccess from '~/components/templates/AcademyAccess.vue'
import PageTitle from '~/components/atoms/PageTitle.vue'
import Button from '~/components/ui/Button.vue'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import type { AdminContext } from '~/lib/admin'

const { supportSession, session, signOut, busy } = usePortalAuth()
const client = usePortal()
const config = useRuntimeConfig().public
const restricted = shallowRef<AdminContext>()
const academy =
  ['customer-managed', 'customer-self-hosted'].includes(config.installationEdition) && !!config.installationId
watch(
  supportSession,
  (actor, _, cleanup) => {
    restricted.value = undefined
    if (!client || !actor || !academy) return
    const controller = new AbortController()
    cleanup(() => controller.abort())
    restricted.value = {
      client,
      session: actor,
      signal: controller.signal,
      permissions: [],
      roles: [],
      zone: 'UTC',
      academy: { installationId: config.installationId, writable: false },
    }
  },
  { immediate: true, flush: 'sync' },
)
</script>
<template>
  <main class="mx-auto grid w-full max-w-4xl gap-5 p-4 md:p-8">
    <div class="flex flex-wrap justify-end gap-3">
      <Button v-if="session && academy" variant="outline" as-child
        ><NuxtLink to="/learning">Zurück zu Meine Kurse</NuxtLink></Button
      >
      <Button v-if="session && academy" variant="outline" as-child
        ><NuxtLink to="/administration">Verwaltung</NuxtLink></Button
      >
      <Button variant="outline" :disabled="busy" @click="signOut">Abmelden</Button>
    </div>
    <template v-if="restricted">
      <PageTitle title="Befristeter Supportzugriff" :level="1" />
      <AcademyAccess :key="restricted.session.user.id" :ctx="restricted" />
    </template>
    <AcademyOperations v-else-if="session && academy" v-slot="{ ctx }" title="Befristeter Supportzugriff"
      ><AcademyAccess :ctx="ctx"
    /></AcademyOperations>
    <p v-else role="alert">Kein Zugriff auf die Diagnose dieser Installation.</p>
  </main>
</template>
