<script setup lang="ts">
import { useRoute, navigateTo } from '#app'
import { ref, shallowRef, watch } from 'vue'
import { ArrowLeft, MessageSquare } from 'lucide-vue-next'
import { z } from 'zod'
import PageHeader from '~/components/atoms/PageHeader.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import PeopleEvidence from '~/components/templates/PeopleEvidence.vue'
import Button from '~/components/ui/Button.vue'
import Card from '~/components/ui/Card.vue'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import { personDetails, type PeopleContext } from '~/lib/people-details'

const route = useRoute()
const client = usePortal()
const { session, permissions } = usePortalAuth()
const ctx = shallowRef<PeopleContext>()
const user = shallowRef<string>()
const loadedName = ref('')
watch(
  [session, permissions, () => route.fullPath],
  (_, __, cleanup) => {
    const controller = new AbortController()
    cleanup(() => controller.abort())
    ctx.value = undefined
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
    const nextCtx: PeopleContext = {
      client,
      session: session.value,
      permissions: permissions.value,
      roles: [],
      signal: controller.signal,
    }
    ctx.value = nextCtx
    void personDetails(nextCtx, user.value)
      .then((details) => {
        if (!controller.signal.aborted && details.display_name) loadedName.value = details.display_name
      })
      .catch(() => {
        // PeopleEvidence handles denied or unavailable feedback.
      })
  },
  { immediate: true, flush: 'sync' },
)
</script>
<template>
  <div v-if="ctx && user" class="mx-auto grid min-w-0 max-w-5xl gap-4">
    <PageHeader :title="loadedName || 'Profil'" eyebrow="Personen" :level="2">
      <template #actions>
        <Button as-child variant="outline" size="sm">
          <NuxtLink to="/people">
            <ArrowLeft class="size-4" aria-hidden="true" />
            Zurück zu Personen
          </NuxtLink>
        </Button>
        <Button as-child size="sm">
          <NuxtLink :to="{ path: '/chat', query: { contact: user } }">
            <MessageSquare class="size-4" aria-hidden="true" />
            Nachricht senden
          </NuxtLink>
        </Button>
      </template>
    </PageHeader>
    <Card class="overflow-hidden p-0">
      <PeopleEvidence
        :ctx="ctx"
        :person="{
          id: user,
          display_name: loadedName || 'Profil',
          bio_de: null,
          bio_en: null,
          country: '',
          luminovia_user_id: null,
        }"
      />
    </Card>
  </div>
  <AsyncState v-else state="denied" />
</template>
