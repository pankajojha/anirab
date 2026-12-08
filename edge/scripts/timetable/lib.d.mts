// Types for lib.mjs, used by the tests only.
export function normalize(raw: any): any;
export function insertStatements(table: string, cols: string[], rows: unknown[][]): string[];
export function buildStatements(n: any, importedAt: string): string[];
export function rowCounts(n: any): Record<string, number>;
