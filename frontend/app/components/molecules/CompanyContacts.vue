<script setup lang="ts">
import Badge from '~/components/ui/Badge.vue'
import Button from '~/components/ui/Button.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import type { CompanyContact } from '~/lib/company-directory'

defineProps<{ rows: CompanyContact[]; loading: boolean; more: boolean; failure?: 'unavailable' | 'denied' }>()
defineEmits<{ load: []; edit: [contact: CompanyContact | null] }>()
</script>

<template>
  <section class="space-y-3 border-t border-hairline pt-4" aria-label="Ansprechpersonen">
    <h3 class="font-semibold">Ansprechpersonen</h3>
    <Button size="sm" variant="outline" :disabled="loading" @click="$emit('edit', null)"
      >Kontakt anlegen</Button
    >
    <ul class="divide-y divide-hairline text-sm">
      <li v-for="row in rows" :key="row.id" class="space-y-1 py-3 wrap-anywhere">
        <p class="font-medium">
          {{ row.name || 'Ohne Namen' }} <Badge v-if="row.archived_at" variant="secondary">Archiviert</Badge>
        </p>
        <p v-if="row.position" class="text-muted-foreground">{{ row.position }}</p>
        <p v-if="row.email">{{ row.email }}</p>
        <p v-if="row.phone">{{ row.phone }}</p>
        <Button size="sm" variant="ghost" :disabled="loading" @click="$emit('edit', row)"
          >Kontakt bearbeiten</Button
        >
      </li>
    </ul>
    <AsyncState v-if="loading" state="loading" />
    <AsyncState v-else-if="failure" :state="failure" @retry="$emit('load')" />
    <p v-else-if="!rows.length" class="text-sm text-muted-foreground">Keine Ansprechpersonen hinterlegt.</p>
    <Button v-else-if="more" variant="outline" class="w-full" @click="$emit('load')"
      >Weitere Kontakte laden</Button
    >
  </section>
</template>
