<script setup lang="ts">
import { useRoute, navigateTo } from '#app'
import { shallowRef, watch } from 'vue'
import { z } from 'zod'
import AsyncState from '~/components/molecules/AsyncState.vue'
import PeopleEvidence from '~/components/templates/PeopleEvidence.vue'
import Card from '~/components/ui/Card.vue'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import type { PeopleContext } from '~/lib/people-details'
definePageMeta({ path: '/people/:id' })
const route = useRoute()
const client = usePortal()
const { session, permissions } = usePortalAuth()
const ctx = shallowRef<PeopleContext>()
const user = shallowRef<string>()
watch(
  [session, permissions, () => route.fullPath],
  (_, __, cleanup) => {
    const controller = new AbortController()
    cleanup(() => controller.abort())
    ctx.value = undefined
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
  },
  { immediate: true, flush: 'sync' },
)
</script>
<template>
  <Card v-if="ctx && user">
    <PeopleEvidence
      :ctx="ctx"
      :person="{
        id: user,
        display_name: 'Profil',
        bio_de: null,
        bio_en: null,
        country: '',
        luminovia_user_id: null,
      }"
    />
  </Card>
  <AsyncState v-else state="denied" />
</template>
