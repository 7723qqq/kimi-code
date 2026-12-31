import type { WebContents } from 'electron';

import type { BrowserDeviceState } from '../../shared/browser-device';

interface DeviceZoom {
  mode: ReturnType<WebContents['getZoomMode']>;
  page: number;
  layout: number;
}

const overrides = new WeakMap<WebContents, DeviceZoom>();

export function browserPageZoom(contents: WebContents): number {
  return overrides.get(contents)?.page ?? contents.getZoomFactor();
}

export function setBrowserPageZoom(contents: WebContents, factor: number): void {
  const override = overrides.get(contents);
  if (override) override.page = factor;
  else contents.setZoomFactor(factor);
}

export function browserLayoutZoom(contents: WebContents): number {
  return overrides.get(contents)?.layout ?? 1;
}

export function setBrowserLayoutZoom(contents: WebContents, layout: number): void {
  const previous = overrides.get(contents);
  if (layout === 1) {
    if (!previous) return;
    if (!contents.isDestroyed()) {
      contents.setZoomFactor(previous.page);
      contents.setZoomMode(previous.mode);
    }
    overrides.delete(contents);
    return;
  }
  if (!previous) {
    overrides.set(contents, { mode: contents.getZoomMode(), page: contents.getZoomFactor(), layout });
    contents.setZoomMode('isolated');
  } else previous.layout = layout;
  if (!previous || contents.getZoomFactor() !== layout) contents.setZoomFactor(layout);
}

export function deviceLayoutZoom(device: BrowserDeviceState, density: number): number {
  // Blink ceils the emulated DIP size in host pixels, then converts it back with
  // a half-pixel bias. At 125%, 393 becomes 492 physical pixels and 394 CSS px.
  const drifts = (size: number) => Math.floor((Math.ceil(size * density) + 0.5) / density) !== size;
  if (density <= 1 || (!drifts(device.width) && !drifts(device.height))) return 1;
  // Four DIPs map exactly to the Windows quarter-step densities. Counter-scale
  // both the preview and the reported DPR; the page sees its original CSS size.
  return 4;
}
