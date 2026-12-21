<script setup lang="ts">
// The Rust-only installation has no legacy reset socket or schema replay.
// Drop old fragments, query strings and unverified status receipts.
definePageMeta({
  path: '/admin/reset',
  alias: ['/reset', '/reset-status'],
  redirect: () => ({ path: '/admin', query: {}, hash: '', replace: true }),
})
</script>
<template><span /></template>
