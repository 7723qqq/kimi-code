import { describe, expect, it } from 'bun:test';

import { decideUpdate, resolveUpdateChannel, updateChannelForVersion } from '#/cli/update/select';
import type { ChannelSelection } from '#/cli/update/types';

const DEV = '2.5.0-canary.202610260043';
const FIXED_DEV = '0.0.0-canary.42';
const DEFAULT: ChannelSelection = { channel: 'latest', origin: 'default' };
const DEV_DEFAULT: ChannelSelection = { channel: 'canary', origin: 'default' };
const LATEST_ENV: ChannelSelection = { channel: 'latest', origin: 'env' };
const DEV_ENV: ChannelSelection = { channel: 'canary', origin: 'env' };

describe('updateChannelForVersion', () => {
  it('recognizes only canary prereleases as canary', () => {
    expect(updateChannelForVersion(DEV)).toBe('canary');
    expect(updateChannelForVersion('2.5.0')).toBe('latest');
    expect(updateChannelForVersion('2.5.0-rc.1')).toBe('latest');
    expect(updateChannelForVersion('not-a-version')).toBe('latest');
  });
});

describe('resolveUpdateChannel', () => {
  it('follows the installed channel when KIMI_CODE_UPDATE_CHANNEL is unset or blank', () => {
    expect(resolveUpdateChannel('2.5.0', 'npm-global', {})).toEqual(DEFAULT);
    expect(resolveUpdateChannel(FIXED_DEV, 'native', {})).toEqual(DEV_DEFAULT);
    expect(resolveUpdateChannel(FIXED_DEV, 'native', { KIMI_CODE_UPDATE_CHANNEL: '  ' })).toEqual(DEV_DEFAULT);
  });

  it('accepts latest and canary case-insensitively', () => {
    expect(resolveUpdateChannel(FIXED_DEV, 'native', { KIMI_CODE_UPDATE_CHANNEL: 'latest' })).toEqual(LATEST_ENV);
    expect(resolveUpdateChannel('2.5.0', 'npm-global', { KIMI_CODE_UPDATE_CHANNEL: ' Canary ' })).toEqual(DEV_ENV);
  });

  it('rejects stable from the environment variable', () => {
    expect(resolveUpdateChannel('2.5.0', 'native', { KIMI_CODE_UPDATE_CHANNEL: 'stable' })).toEqual({
      channel: 'latest',
      origin: 'invalid',
      raw: 'stable',
    });
  });

  it('prefers the configured update_channel over Homebrew, environment and version defaults', () => {
    expect(
      resolveUpdateChannel('2.5.0', 'homebrew', { KIMI_CODE_UPDATE_CHANNEL: 'canary' }, 'stable'),
    ).toEqual({ channel: 'stable', origin: 'config' });
    expect(resolveUpdateChannel(FIXED_DEV, 'native', {}, 'latest')).toEqual({
      channel: 'latest',
      origin: 'config',
    });
  });

  it('falls back to the installed channel for an unknown value and keeps it for the warning', () => {
    expect(resolveUpdateChannel(FIXED_DEV, 'native', { KIMI_CODE_UPDATE_CHANNEL: 'nightly' })).toEqual({
      channel: 'canary',
      origin: 'invalid',
      raw: 'nightly',
    });
  });

  it('always uses latest for Homebrew and ignores the channel variable', () => {
    expect(resolveUpdateChannel(FIXED_DEV, 'homebrew', { KIMI_CODE_UPDATE_CHANNEL: 'canary' })).toEqual({
      channel: 'latest',
      origin: 'homebrew',
    });
    expect(resolveUpdateChannel('2.5.0', 'homebrew', { KIMI_CODE_UPDATE_CHANNEL: 'nightly' })).toEqual({
      channel: 'latest',
      origin: 'homebrew',
    });
  });
});

describe('decideUpdate', () => {
  it('upgrades within a channel only when the target is newer', () => {
    expect(decideUpdate('2.4.0', { channel: 'latest', latest: '2.5.0' })).toEqual({
      kind: 'upgrade',
      target: { channel: 'latest', version: '2.5.0' },
    });
    expect(decideUpdate('0.0.0-canary.99', { channel: 'canary', latest: '0.0.0-canary.100' })).toEqual({
      kind: 'upgrade',
      target: { channel: 'canary', version: '0.0.0-canary.100' },
    });
  });

  it('returns none for an equal, older, missing, or invalid same-channel target', () => {
    for (const latest of ['2.4.0', '2.3.0', null, 'not-a-version']) {
      expect(decideUpdate('2.4.0', { channel: 'latest', latest })).toEqual({ kind: 'none' });
    }
    expect(decideUpdate('not-a-version', { channel: 'latest', latest: '2.5.0' })).toEqual({ kind: 'none' });
    expect(decideUpdate('0.0.0-canary.100', { channel: 'canary', latest: FIXED_DEV })).toEqual({ kind: 'none' });
  });

  it('switches in either direction without comparing versions across channels', () => {
    expect(decideUpdate(DEV, { channel: 'latest', latest: '2.4.1' })).toEqual({
      kind: 'switch-channel',
      sourceChannel: 'canary',
      target: { channel: 'latest', version: '2.4.1' },
    });
    expect(decideUpdate('2.5.0', { channel: 'canary', latest: '0.0.0-canary.43' })).toEqual({
      kind: 'switch-channel',
      sourceChannel: 'latest',
      target: { channel: 'canary', version: '0.0.0-canary.43' },
    });
  });

  it('uses the selected channel rather than the target version suffix', () => {
    expect(decideUpdate(DEV, { channel: 'latest', latest: DEV })).toEqual({
      kind: 'switch-channel',
      sourceChannel: 'canary',
      target: { channel: 'latest', version: DEV },
    });
  });

  it('upgrades to newer releases on stable without requiring channel-switch confirmation', () => {
    expect(decideUpdate('2.4.0', { channel: 'stable', latest: '2.5.0' })).toEqual({
      kind: 'upgrade',
      target: { channel: 'stable', version: '2.5.0' },
    });
    expect(decideUpdate(DEV, { channel: 'stable', latest: '2.5.0' })).toEqual({
      kind: 'upgrade',
      target: { channel: 'stable', version: '2.5.0' },
    });
  });

  it('waits without downgrading when the stable pointer is equal or older', () => {
    expect(decideUpdate('2.5.0', { channel: 'stable', latest: '2.4.0' })).toEqual({ kind: 'none' });
    expect(decideUpdate('2.5.0', { channel: 'stable', latest: '2.5.0' })).toEqual({ kind: 'none' });
    expect(decideUpdate('2.5.0-canary.2', { channel: 'stable', latest: '2.5.0-canary.1' })).toEqual({
      kind: 'none',
    });
  });

  it('rejects prerelease targets on stable even when the pointer is misconfigured', () => {
    expect(decideUpdate('2.4.0', { channel: 'stable', latest: '2.5.0-canary.1' })).toEqual({
      kind: 'none',
    });
  });

  it('normalizes the pointer version so no whitespace or v prefix reaches the install argv', () => {
    expect(decideUpdate('2.4.0', { channel: 'latest', latest: ' 2.5.0 ' })).toEqual({
      kind: 'upgrade',
      target: { channel: 'latest', version: '2.5.0' },
    });
    expect(decideUpdate('2.4.0', { channel: 'latest', latest: '\tv2.5.0\n' })).toEqual({
      kind: 'upgrade',
      target: { channel: 'latest', version: '2.5.0' },
    });
    expect(decideUpdate('2.5.0', { channel: 'canary', latest: ' v2.4.0 ' })).toEqual({
      kind: 'switch-channel',
      sourceChannel: 'latest',
      target: { channel: 'canary', version: '2.4.0' },
    });
  });

  it('never carries a shell metacharacter into the target version', () => {
    for (const latest of ['=2.5.0', '2.5.0 & calc', '2.5.0;calc', '2.5.0|c', '2.5.0%PATH%']) {
      expect(decideUpdate('2.4.0', { channel: 'latest', latest })).toEqual({ kind: 'none' });
    }
  });
});
