import { readFileSync } from 'node:fs';
import { createHash } from 'node:crypto';
import { pathToFileURL } from 'node:url';

export function validateContract(contract, cargo) {
  const sdk = contract.sdk;
  if (contract.schemaVersion !== 1 || !sdk ||
      sdk.repository !== 'miilo-ai/miilo-sdk' ||
      !/^\d+\.\d+\.\d+$/.test(sdk.version) ||
      !/^[a-f0-9]{40}$/.test(sdk.revision)) {
    throw new Error('Invalid published SDK dependency contract');
  }
  if (!cargo.includes(`rev = "${sdk.revision}"`)) {
    throw new Error('Cargo SDK pin differs from the release dependency contract');
  }
  return sdk;
}

export function verifyArtifact(bytes, sums, filename) {
  const entries = sums.split(/\r?\n/)
    .map(line => line.match(/^([a-f0-9]{64})\s+\*?(.+)$/i))
    .filter(match => match && match[2].replace(/^\.\//, '') === filename);
  if (entries.length !== 1 ||
      createHash('sha256').update(bytes).digest('hex') !== entries[0][1].toLowerCase()) {
    throw new Error('Missing, ambiguous or mismatched published SDK checksum');
  }
}

export async function check() {
  const sdk = validateContract(
    JSON.parse(readFileSync('release-dependencies.json', 'utf8')),
    readFileSync('Cargo.toml', 'utf8'));
  const headers = { Accept: 'application/vnd.github+json' };
  if (process.env.GH_TOKEN) headers.Authorization = `Bearer ${process.env.GH_TOKEN}`;
  async function metadata(path) {
    const response = await fetch(`https://api.github.com/repos/${sdk.repository}/${path}`,
      { headers, signal: AbortSignal.timeout(30000) });
    if (!response.ok) throw new Error(`Published SDK dependency unavailable (${response.status})`);
    return response.json();
  }
  const release = await metadata(`releases/tags/v${sdk.version}`);
  const commit = await metadata(`commits/v${sdk.version}`);
  if (release.draft || release.prerelease || release.tag_name !== `v${sdk.version}` ||
      commit.sha !== sdk.revision) {
    throw new Error('SDK release/tag does not match the compiled dependency');
  }
  async function asset(name) {
    const entry = release.assets.find(item => item.name === name && item.state === 'uploaded');
    const prefix = `https://github.com/${sdk.repository}/releases/download/v${sdk.version}/`;
    if (!entry || !entry.browser_download_url.startsWith(prefix)) {
      throw new Error(`SDK published artifact missing: ${name}`);
    }
    // Never send the repository token to release download redirects.
    const response = await fetch(entry.browser_download_url,
      { signal: AbortSignal.timeout(60000) });
    if (!response.ok) throw new Error(`SDK artifact download failed (${response.status})`);
    return Buffer.from(await response.arrayBuffer());
  }
  const filename = `miilo-adapter-sdk-${sdk.version}.crate`;
  verifyArtifact(await asset(filename), (await asset('SHA256SUMS')).toString('utf8'), filename);
  console.log(`Published SDK ${sdk.version}, checksum and exact Cargo dependency pin verified.`);
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  check().catch(error => { console.error(error.message); process.exitCode = 1; });
}
