export const tableOwnsKey = (target: { closest(selector: string): unknown } | null): boolean => !target?.closest('.section-row');
