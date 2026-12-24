import type { RouterConfig } from '@nuxt/schema'
import type { RouteRecordRaw } from 'vue-router'

// Resolve the old portal URLs before mounting a page, so the first request
// can already target the selected item. Keep filters and anchored documents.
export default {
  routes: (routes) => {
    const mappings: Record<string, string> = {
      '/welcome': '/',
      '/availability': '/calendar',
      '/replacements': '/jobs',
      '/client': '/',
      '/chats': '/chat',
      '/timesheets': '/finance',
      '/accounting': '/finance/accounting',
      '/analytics': '/finance/analytics',
      '/analytics/learning': '/finance/analytics/learning',
    }
    const aliases: RouteRecordRaw[] = Object.entries(mappings).map(([path, target]) => ({
      path,
      redirect: (to) => ({ path: target, query: to.query, hash: to.hash }),
    }))
    aliases.push(
      {
        path: '/jobs/:id',
        redirect: (to) => ({
          path: '/jobs',
          query: { ...to.query, job: 'id' in to.params ? to.params.id : undefined },
          hash: to.hash,
        }),
      },
      {
        path: '/courses/:id/workspace',
        redirect: (to) => ({
          path: '/courses',
          query: {
            ...to.query,
            run: 'id' in to.params ? to.params.id : undefined,
            view: 'course',
            ...(to.hash === '#course-lti'
              ? { section: 'lti' }
              : to.hash === '#course-closeout'
                ? { section: 'teaching' }
                : {}),
          },
          hash: to.hash,
        }),
      },
      {
        path: '/wiki',
        redirect: (to) => {
          const query = { ...to.query }
          const section = query.section
          delete query.section
          if (section === 'help' || section === 'support') {
            if (section === 'support') query.section = 'support'
            return { path: '/assistance', query, hash: to.hash }
          }
          return { path: '/chats/forum', query, hash: to.hash }
        },
      },
      {
        path: '/admin/assignments',
        redirect: (to) => ({
          path:
            to.query.view === 'jobs' || to.query.view === 'appeals' || 'job' in to.query
              ? '/job-board'
              : '/orders',
          query: to.query,
          hash: to.hash,
        }),
      },
    )
    return [...routes, ...aliases.filter((entry) => !routes.some((route) => route.path === entry.path))]
  },
  scrollBehavior(to, _from, savedPosition) {
    if (savedPosition) return savedPosition
    if (to.hash) return { el: to.hash }
    return { top: 0, behavior: 'instant' }
  },
} satisfies RouterConfig
