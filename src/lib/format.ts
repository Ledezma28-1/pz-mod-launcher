export function size(bytes: number, language: string): string {
  const f = new Intl.NumberFormat(language, { maximumFractionDigits: 1 });
  if (bytes >= 1024 ** 3) return `${f.format(bytes / 1024 ** 3)} GB`;
  if (bytes >= 1024 ** 2) return `${f.format(bytes / 1024 ** 2)} MB`;
  return `${Math.max(1, Math.round(bytes / 1024))} KB`;
}
