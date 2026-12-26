export default defineAppConfig({
  ui: {
    colors: {
      primary: 'blue',
      secondary: 'slate',
      success: 'emerald',
      info: 'sky',
      warning: 'amber',
      error: 'rose',
      neutral: 'slate',
    },
    button: {
      slots: {
        base: 'min-h-11 justify-center font-semibold cursor-pointer transition-all duration-150 focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-ring',
      },
      defaultVariants: {
        size: 'md',
      },
    },
    card: {
      slots: {
        root: 'min-w-0 rounded-2xl border border-hairline/90 ring-0 text-card-foreground shadow-xs transition-[color,background-color,border-color,box-shadow,translate] duration-150',
        header: 'p-5 pb-3',
        body: 'p-5',
        footer: 'p-5 pt-3',
      },
    },
    modal: {
      slots: {
        content: 'rounded-2xl border border-hairline bg-elevated shadow-lg',
        title: 'font-display text-lg font-semibold tracking-tight wrap-anywhere',
        description: 'text-sm text-muted-foreground',
      },
    },
    slideover: {
      slots: {
        content: 'border-hairline bg-elevated shadow-lg',
        title: 'font-display text-lg font-semibold tracking-tight wrap-anywhere',
        description: 'text-sm text-muted-foreground',
      },
    },
    badge: {
      slots: {
        base: 'max-w-full rounded-full font-semibold whitespace-normal wrap-anywhere',
      },
    },
    alert: {
      slots: {
        root: 'rounded-xl',
      },
    },
    input: {
      slots: {
        base: 'min-h-11 rounded-lg',
      },
    },
    textarea: {
      slots: {
        base: 'rounded-lg',
      },
    },
    select: {
      slots: {
        base: 'min-h-11 rounded-lg',
      },
    },
    tabs: {
      slots: {
        trigger: 'min-h-10 font-medium',
      },
    },
    table: {
      slots: {
        root: 'min-w-0 overflow-x-auto',
      },
    },
  },
})
