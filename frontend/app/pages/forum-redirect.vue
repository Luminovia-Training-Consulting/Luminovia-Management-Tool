<script setup lang="ts">
definePageMeta({
  path: '/forum',
  redirect: (to) => ({ path: '/chats/forum', query: to.query, hash: to.hash }),
})
</script>
<template><span /></template>
