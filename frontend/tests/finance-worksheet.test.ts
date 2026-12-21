import { it, expect } from 'vitest'
import { calculateSummary, emptyUnit } from '../app/lib/finance-worksheet'
it('discloses only the computed lecturer totals in the optional note and rejects duplicate units', () => {
  const unit = {
    ...emptyUnit(),
    kind: 'nonTeaching' as const,
    day: '2026-03-20',
    reason: 'customerNonTeaching' as const,
    agreedFee: '200',
    originalCustomerFee: '512.42',
    receivedCustomerCompensation: '256.21',
  }
  const result = calculateSummary([unit], 'Europe/Berlin', 'EUR')
  expect(result.summary?.cents).toBe(10000)
  expect(result.summary?.text).toContain('100,00')
  expect(result.summary?.text).not.toMatch(/512|256/)
  expect(calculateSummary([unit, unit], 'Europe/Berlin', 'EUR').summary).toBeUndefined()
})
