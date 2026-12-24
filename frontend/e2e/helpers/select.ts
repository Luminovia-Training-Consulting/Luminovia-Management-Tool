import { expect, type Locator, type Page } from '@playwright/test'

export type SelectTarget = string | RegExp | { label: string | RegExp }

async function resolveNativeOptionValue(
  trigger: Locator,
  pattern: RegExp,
  timeout?: number,
): Promise<string> {
  const matched: { value: string | null } = { value: null }
  const pollOptions = timeout !== undefined ? { timeout } : undefined
  await expect
    .poll(async () => {
      const value = await trigger.evaluate(
        (el, arg) => {
          if (!(el instanceof HTMLSelectElement)) return null
          const matcher = new RegExp(arg.source, arg.flags)
          const option = Array.from(el.options).find((item) => matcher.test(item.textContent?.trim() ?? ''))
          return option ? option.value : null
        },
        { source: pattern.source, flags: pattern.flags },
      )
      matched.value = value
      return value !== null
    }, pollOptions)
    .toBe(true)
  if (matched.value === null) {
    throw new Error(`No matching <option> found for ${pattern}`)
  }
  return matched.value
}

export async function selectUiOption(
  page: Page,
  trigger: Locator,
  target: SelectTarget,
  options?: { timeout?: number },
): Promise<void> {
  const timeout = options?.timeout
  const waitOptions = timeout !== undefined ? { timeout } : undefined
  await trigger.waitFor({ state: 'visible', ...(waitOptions ?? {}) })

  const isNativeSelect = await trigger.evaluate((el) => el.tagName === 'SELECT')
  if (isNativeSelect) {
    if (target instanceof RegExp) {
      const value = await resolveNativeOptionValue(trigger, target, timeout)
      await trigger.selectOption(value, waitOptions)
      return
    }
    if (typeof target === 'object') {
      if (target.label instanceof RegExp) {
        const value = await resolveNativeOptionValue(trigger, target.label, timeout)
        await trigger.selectOption(value, waitOptions)
        return
      }
      await trigger.selectOption({ label: target.label }, waitOptions)
      return
    }
    await trigger.selectOption(target, waitOptions)
    return
  }

  const label = typeof target === 'object' && !(target instanceof RegExp) ? target.label : target
  await trigger.click(waitOptions)
  await page
    .getByRole('listbox')
    .first()
    .waitFor({ state: 'visible', ...(waitOptions ?? {}) })

  const exactOption = page.getByRole('option', {
    name: label,
    exact: typeof label === 'string',
  })
  const optionToClick =
    typeof label === 'string' && (await exactOption.count()) === 0
      ? page.getByRole('option', { name: label, exact: false }).first()
      : exactOption.first()
  await optionToClick.waitFor({ state: 'visible', ...(waitOptions ?? {}) })
  await optionToClick.click(waitOptions)
}
