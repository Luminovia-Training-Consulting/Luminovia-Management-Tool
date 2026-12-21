<script setup lang="ts">
import { computed } from 'vue'
import { useRoute } from '#app'
import { useInstallation } from '~/composables/useInstallation'
import { taskScope } from '~/lib/closeout'
import AdminAccess from '~/components/templates/AdminAccess.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import FollowupTasks from '~/components/templates/FollowupTasks.vue'

const route = useRoute()
const { capabilities, state, refresh } = useInstallation()
const scope = computed(() =>
  capabilities.value && !capabilities.value.academy ? taskScope(route.query, capabilities.value.lms) : null,
)
</script>
<template>
  <AsyncState v-if="state !== 'ready'" :state="state" @retry="refresh" />
  <AsyncState v-else-if="!scope" state="denied" />
  <AdminAccess v-else v-slot="{ ctx }"
    ><FollowupTasks :key="route.fullPath" :ctx="ctx" :task-id="scope.id" :escalation="scope.escalation"
  /></AdminAccess>
</template>
