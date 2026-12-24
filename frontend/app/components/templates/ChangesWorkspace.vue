<script setup lang="ts">
import { computed } from 'vue'
import { useRoute } from '#app'
import { z } from 'zod'
import AssignmentChanges from '~/components/templates/AssignmentChanges.vue'
import AssignmentAmendment from '~/components/templates/AssignmentAmendment.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import { changeScope } from '~/lib/assignment-changes'

const route = useRoute()
const id = computed(() => String(('id' in route.params ? route.params.id : '') || ''))
const scope = computed(() => changeScope(route.query.job, route.query.claim))
const invalidId = computed(() => Boolean(id.value && !z.uuid().safeParse(id.value).success))
</script>
<template>
  <AsyncState v-if="!scope || invalidId" state="denied" message="Dieser Änderungslink ist ungültig." />
  <AssignmentAmendment v-else-if="id" :id="id" />
  <AssignmentChanges
    v-else
    :scope="scope"
    :history="route.query.view === 'history'"
    :begin="route.query.new === '1' && !!(scope.claim || scope.job)"
    :cancel="route.query.cancel === '1'"
  />
</template>
