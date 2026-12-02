import test from 'node:test';
import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { validateContract, verifyArtifact } from './sdk-artifact.mjs';

test('an unpublished or different Cargo pin cannot satisfy the release contract', () => {
  const contract = {schemaVersion: 1, sdk: {repository: 'miilo-ai/miilo-sdk', version: '0.4.0', revision: 'a'.repeat(40)}};
  assert.throws(() => validateContract(contract, 'rev = "different"'), /Cargo SDK pin/);
  assert.equal(validateContract(contract, `rev = "${'a'.repeat(40)}"`).version, '0.4.0');
});
test('SDK artifacts require an exact checksum, not merely an uploaded filename', () => {
  const bytes = Buffer.from('synthetic SDK artifact');
  const sum = createHash('sha256').update(bytes).digest('hex') + '  sdk.crate\n';
  verifyArtifact(bytes, sum, 'sdk.crate');
  assert.throws(() => verifyArtifact(Buffer.from('corrupt'), sum, 'sdk.crate'), /checksum/);
  assert.throws(() => verifyArtifact(bytes, sum + sum, 'sdk.crate'), /checksum/);
  assert.throws(() => verifyArtifact(bytes, sum, 'missing.crate'), /checksum/);
});
