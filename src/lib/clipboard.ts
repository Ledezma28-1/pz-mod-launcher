export async function copyText(text: string, write = (x: string) => navigator.clipboard.writeText(x)): Promise<boolean> {
  try {
    await write(text);
    return true;
  } catch {
    return false;
  }
}
