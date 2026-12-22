export function readText(k: string): string | null {
  try {
    return localStorage.getItem(k);
  } catch {
    return null;
  }
}

export function writeText(k: string, v: string) {
  try {
    localStorage.setItem(k, v);
  } catch {
  }
}
