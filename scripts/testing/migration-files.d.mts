/** Ordered SQL inputs available in the checkout used by integration tests. */
export function migrationNames(): string[];
export function readMigrationText(name: string): Promise<string>;
