const kept = new Map<string, Intl.NumberFormat>();

export function numberFormat(language: string, digits: number): Intl.NumberFormat {
  const key = `${language}|${digits}`;
  let f = kept.get(key);
  if (!f) {
    f = new Intl.NumberFormat(language, { minimumFractionDigits: digits, maximumFractionDigits: digits });
    kept.set(key, f);
  }
  return f;
}
