import { mkdtemp, rm } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';

import { afterEach, describe, expect, it } from 'bun:test';

import { OAuthUnauthorizedError } from '../src/errors';
import { OAuthManager } from '../src/oauth-manager';
import { FileTokenStorage } from '../src/storage';
import type { OAuthFlowConfig, TokenInfo } from '../src/types';

const STORAGE_NAME = 'kimi-code';
const dirs: string[] = [];

function validToken(accessToken: string, refreshToken: string): TokenInfo {
  return {
    accessToken,
    refreshToken,
    tokenType: 'Bearer',
    scope: '',
    expiresIn: 3600,
    expiresAt: Math.floor(Date.now() / 1000) + 3600,
  };
}

async function setup(
  refresh: () => Promise<TokenInfo>,
): Promise<{ storage: FileTokenStorage; manager: OAuthManager }> {
  const dir = await mkdtemp(join(tmpdir(), 'kimi-oauth-edge-403-'));
  dirs.push(dir);
  const storage = new FileTokenStorage(join(dir, 'credentials'));
  await storage.save(STORAGE_NAME, {
    accessToken: 'at-stale',
    refreshToken: 'rt-original',
    tokenType: 'Bearer',
    scope: '',
    expiresIn: 600,
    expiresAt: Math.floor(Date.now() / 1000) + 60,
  });
  const config: OAuthFlowConfig = {
    name: STORAGE_NAME,
    oauthHost: 'https://oauth.example.test',
    clientId: 'test-client-id',
  };
  const manager = new OAuthManager({
    config,
    storage,
    configDir: join(dir, 'home'),
    sleep: () => Promise.resolve(),
    refreshTokenImpl: refresh,
  });
  return { storage, manager };
}

afterEach(async () => {
  while (dirs.length > 0) {
    await rm(dirs.pop()!, { recursive: true, force: true });
  }
});

function nextRefreshResponse(responses: Array<() => Promise<TokenInfo>>): Promise<TokenInfo> {
  const next = responses.shift();
  if (next !== undefined) return next();
  return Promise.resolve(validToken('at-fresh', 'rt-fresh'));
}

describe('OAuthManager non-grant refresh errors', () => {
  it('keeps the refresh token after a non-grant HTTP 403 and retries on the next refresh', async () => {
    const responses: Array<() => Promise<TokenInfo>> = [
      () =>
        Promise.reject(
          new OAuthUnauthorizedError('Blocked by edge gateway', {
            httpStatus: 403,
            oauthErrorCode: 'forbidden',
          }),
        ),
      () => Promise.resolve(validToken('at-fresh', 'rt-fresh')),
    ];
    const { storage, manager } = await setup(() => nextRefreshResponse(responses));

    await expect(manager.ensureFresh()).rejects.toThrow();
    expect((await storage.load(STORAGE_NAME))?.refreshToken).toBe('rt-original');

    await expect(manager.ensureFresh()).resolves.toBe('at-fresh');
    expect((await storage.load(STORAGE_NAME))?.refreshToken).toBe('rt-fresh');
    expect(responses).toHaveLength(0);
  });

  it('still revokes the token for invalid_grant and business revocation codes', async () => {
    const invalidGrant = await setup(() =>
      Promise.reject(
        new OAuthUnauthorizedError('expired', { httpStatus: 400, oauthErrorCode: 'invalid_grant' }),
      ),
    );
    await expect(invalidGrant.manager.ensureFresh()).rejects.toThrow();
    expect((await invalidGrant.storage.load(STORAGE_NAME))?.refreshToken).toBe('');

    const revoked = await setup(() =>
      Promise.reject(
        new OAuthUnauthorizedError('revoked', {
          httpStatus: 403,
          oauthErrorCode: 'REASON_BUSINESS_MEMBER_REMOVED',
        }),
      ),
    );
    await expect(revoked.manager.ensureFresh()).rejects.toThrow();
    const persisted = await revoked.storage.load(STORAGE_NAME);
    expect(persisted?.refreshToken).toBe('');
    expect(persisted?.revokedReasonCode).toBe('REASON_BUSINESS_MEMBER_REMOVED');
  });
});
