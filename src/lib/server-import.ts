
export const MAX_INI = 1024 * 1024;

export function isSharedProfile(text: string, file = ''): boolean {
  return /\.(pzprofile|json)$/i.test(file) || text.trimStart().startsWith('{');
}

export function blankUnused(text: string): string {
  if (isSharedProfile(text)) return text;
  return text.replace(/^(?!\s*(?:Mods|WorkshopItems|Map|PublicName)=)([^=\r\n]*=).*$/gm, '$1');
}

export function downloadPlan(ids: number[], details: { id: number; size: number }[]) {
  const found = details.filter((d) => ids.includes(d.id));
  return {
    ids: found.map((d) => d.id),
    bytes: found.reduce((a, d) => a + Math.max(0, d.size), 0),
    atLeast: found.some((d) => d.size <= 0),
    gone: ids.length - found.length,
  };
}
