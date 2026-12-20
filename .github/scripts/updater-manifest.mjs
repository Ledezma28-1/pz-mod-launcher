// Writes latest.json, the file the app's updater reads, from the release's assets and signatures.
// node updater-manifest.mjs <version> <notes.md> <assets.json> <sig dir> [--important]
// assets.json: `gh release view --json assets -q .assets` (name and url of each file).
// Fails if a file was signed with a key other than the one in src-tauri/tauri.conf.json: an app
// built with the wrong public key could never install a real update.
import { readFileSync, existsSync } from 'node:fs';
import { join } from 'node:path';

const [version, notesFile, assetsFile, sigDir, flag] = process.argv.slice(2);
if (!version || !notesFile || !assetsFile || !sigDir) {
  console.error('usage: updater-manifest.mjs <version> <notes.md> <assets.json> <sig dir> [--important]');
  process.exit(2);
}
const assets = JSON.parse(readFileSync(assetsFile, 'utf8'));
const conf = process.env.TAURI_CONF ?? 'src-tauri/tauri.conf.json';

/** The 8-byte key id inside a minisign public key or signature (base64 of a two-line text). */
function keyId(b64) {
  const line = Buffer.from(b64.trim(), 'base64').toString('utf8').split('\n')[1] ?? '';
  return Buffer.from(line.trim(), 'base64').subarray(2, 10).toString('hex');
}
const publicId = keyId(JSON.parse(readFileSync(conf, 'utf8')).plugins.updater.pubkey);

function entry(suffix) {
  const a = assets.find((x) => x.name.endsWith(suffix));
  if (!a) throw new Error(`no asset ending in ${suffix}`);
  const sig = join(sigDir, `${a.name}.sig`);
  if (!existsSync(sig)) throw new Error(`no signature for ${a.name}`);
  const signature = readFileSync(sig, 'utf8').trim();
  if (keyId(signature) !== publicId) throw new Error(`${a.name} is signed with another key than the app's public key`);
  return { signature, url: a.url };
}

const manifest = {
  version: version.replace(/^v/, ''),
  notes: existsSync(notesFile) ? readFileSync(notesFile, 'utf8').trim() : '',
  pub_date: new Date().toISOString(),
  platforms: { 'windows-x86_64': entry('-setup.exe'), 'linux-x86_64': entry('.AppImage') },
};
if (flag === '--important') manifest.important = true;
process.stdout.write(JSON.stringify(manifest, null, 2) + '\n');
