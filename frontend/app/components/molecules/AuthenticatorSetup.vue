<script setup lang="ts">
import PortalDisclosure from '~/components/atoms/PortalDisclosure.vue'
defineProps<{ enrollment: { qr: string; secret: string } }>()
</script>
<template>
  <div class="grid gap-3 text-sm">
    <p>Scanne den QR-Code mit deiner App und gib den angezeigten Code ein.</p>
    <img
      v-if="enrollment.qr.startsWith('data:image/')"
      :src="enrollment.qr"
      alt="QR-Code zur Einrichtung"
      class="mx-auto size-48 rounded-md bg-primary-foreground p-2"
    />
    <PortalDisclosure label="Schlüssel manuell eingeben">
      <code class="break-all">{{ enrollment.secret }}</code>
    </PortalDisclosure>
  </div>
</template>
