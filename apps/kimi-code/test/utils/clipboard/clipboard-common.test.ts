import { describe, expect, it } from 'bun:test';

import { isFileLikeNativeFormat } from '#/utils/clipboard/clipboard-common';

describe('isFileLikeNativeFormat', () => {
  it('treats Windows file-drop formats as file-like', () => {
    expect(isFileLikeNativeFormat('CF_HDROP')).toBe(true);
    expect(isFileLikeNativeFormat('FileNameW')).toBe(true);
  });

  it('leaves image formats alone', () => {
    expect(isFileLikeNativeFormat('CF_DIB')).toBe(false);
    expect(isFileLikeNativeFormat('CF_BITMAP')).toBe(false);
    expect(isFileLikeNativeFormat('image/png')).toBe(false);
  });
});
