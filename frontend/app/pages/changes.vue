<script setup lang="ts">
import { computed } from 'vue'
import { useRoute } from '#app'
import { z } from 'zod'
import AssignmentChanges from '~/components/templates/AssignmentChanges.vue'
import AssignmentAmendment from '~/components/templates/AssignmentAmendment.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import { changeScope } from '~/lib/assignment-changes'
definePageMeta({ path: '/changes/:id?' })
const route = useRoute()
const id = computed(() => String(route.params.id || ''))
const scope = computed(() => changeScope(route.query.job, route.query.claim))
</script>
<template>
  <AsyncState
    v-if="!scope || (id && !z.uuid().safeParse(id).success)"
    state="denied"
    message="Dieser Änderungslink ist ungültig."
  />
  <AssignmentAmendment v-else-if="id" :id="id" />
  <AssignmentChanges
    v-else
    :scope="scope"
    :history="route.query.view === 'history'"
    :begin="route.query.new === '1' && !!(scope.claim || scope.job)"
    :cancel="route.query.cancel === '1'"
  />
</template>
