<script setup lang="ts">
import { useRoute, navigateTo } from '#app'
import { computed, ref, shallowRef, watch } from 'vue'
import { ArrowLeft, MessageSquare } from 'lucide-vue-next'
import { z } from 'zod'
import PageHeader from '~/components/atoms/PageHeader.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import PeopleEvidence from '~/components/templates/PeopleEvidence.vue'
import Button from '~/components/ui/Button.vue'
import Card from '~/components/ui/Card.vue'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import type { Person } from '~/lib/people-directory'
import type { PeopleContext, PersonDetails } from '~/lib/people-details'

const route = useRoute()
const client = usePortal()
const { session, permissions } = usePortalAuth()
const ctx = shallowRef<PeopleContext>()
const user = shallowRef<string>()
const person = shallowRef<Person>()
const loadedName = ref('')
const isSelf = computed(() => Boolean(user.value && user.value === session.value?.user.id))

watch(
  [session, permissions, () => route.fullPath],
  (_, __, cleanup) => {
    const controller = new AbortController()
    cleanup(() => controller.abort())
    ctx.value = undefined
    person.value = undefined
    loadedName.value = ''
    user.value = z.uuid().safeParse(route.params.id).data
    if (!session.value || !client || !user.value) return
    if (
      route.query.expertise === '1' &&
      permissions.value.includes('users.manage') &&
      permissions.value.includes('qualifications.verify')
    ) {
      void navigateTo({ path: '/admin/accounts', query: { user: user.value } }, { replace: true })
      return
    }
    ctx.value = {
      client,
      session: session.value,
      permissions: permissions.value,
      roles: [],
      signal: controller.signal,
    }
    person.value = {
      id: user.value,
      display_name: 'Profil',
      bio_de: null,
      bio_en: null,
      country: '',
      luminovia_user_id: null,
    }
  },
  { immediate: true, flush: 'sync' },
)

function onLoaded(details: PersonDetails) {
  if (details.display_name) loadedName.value = details.display_name
}
</script>
<template>
  <div v-if="ctx && user && person" class="mx-auto grid min-w-0 max-w-5xl gap-4">
    <PageHeader :title="loadedName || 'Profil'" eyebrow="Personen" :level="2">
      <template #actions>
        <Button as-child variant="outline" size="sm">
          <NuxtLink to="/people">
            <ArrowLeft class="size-4" aria-hidden="true" />
            Zurück zu Personen
          </NuxtLink>
        </Button>
        <Button v-if="!isSelf" as-child size="sm">
          <NuxtLink :to="{ path: '/chat', query: { contact: user } }">
            <MessageSquare class="size-4" aria-hidden="true" />
            Nachricht senden
          </NuxtLink>
        </Button>
      </template>
    </PageHeader>
    <Card class="overflow-hidden p-0">
      <PeopleEvidence :ctx="ctx" :person="person" hide-heading @loaded="onLoaded" />
    </Card>
  </div>
  <AsyncState v-else state="denied" />
</template>
