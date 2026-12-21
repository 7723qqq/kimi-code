import { expect, mock, vi } from 'bun:test';
import { createHash } from 'node:crypto';
import { existsSync, readFileSync } from 'node:fs';
import { join } from 'node:path';
import { createRequire } from 'node:module';
import { JSDOM } from 'jsdom';
import { compileScript, compileTemplate, parse, registerTS } from '@vue/compiler-sfc';

import { createRawIconLoader, kimiIconsDir } from './icon-raw-svg';
import { collectIconSpecifiers, iconScanRoots } from './icon-scan-roots';

type UnknownRecord = Record<string, unknown>;

// Bun has no loader for Vue single-file components: an import of a `.vue`
// file resolves to the file path as a string, so a component renders as an
// unknown element instead of a component. Upstream runs these suites under
// Vitest, where @vitejs/plugin-vue compiles them. This plugin gives the Bun
// test runtime the same treatment, so the component suites actually run.
Bun.plugin({
  name: 'vue-sfc',
  setup(build) {
    build.onLoad({ filter: /\.vue$/ }, async (args) => {
      const source = await Bun.file(args.path).text();
      const id = createHash('sha256').update(args.path).digest('hex').slice(0, 8);
      const scopeId = `data-v-${id}`;
      const { descriptor, errors } = parse(source, { filename: args.path });
      if (errors.length > 0) {
        throw new Error(
          `Failed to parse ${args.path}: ${errors.map((error) => error.message).join('; ')}`,
        );
      }

      const scoped = descriptor.styles.some((style) => style.scoped);
      const parts: string[] = [];
      let bindings: Record<string, string> | undefined;
      if (descriptor.script !== null || descriptor.scriptSetup !== null) {
        const script = compileScript(descriptor, {
          id,
          inlineTemplate: false,
          genDefaultAs: '__sfc__',
          fs: {
            fileExists: (file) => existsSync(file),
            readFile: (file) => {
              try {
                return readFileSync(file, 'utf-8');
              } catch {
                return undefined;
              }
            },
          },
        });
        bindings = script.bindings;
        parts.push(script.content);
      } else {
        parts.push('const __sfc__ = {};');
      }
      if (descriptor.template !== null) {
        const template = compileTemplate({
          source: descriptor.template.content,
          filename: args.path,
          id,
          scoped,
          slotted: descriptor.slotted,
          compilerOptions: { bindingMetadata: bindings, scopeId: scoped ? scopeId : undefined },
        });
        if (template.errors.length > 0) {
          throw new Error(
            `Failed to compile the template of ${args.path}: ${template.errors
              .map((error) => (error instanceof Error ? error.message : String(error)))
              .join('; ')}`,
          );
        }
        parts.push(template.code);
        parts.push('__sfc__.render = render;');
      }
      if (scoped) parts.push(`__sfc__.__scopeId = ${JSON.stringify(scopeId)};`);
      parts.push('export default __sfc__;');
      return { contents: parts.join('\n'), loader: 'ts' };
    });
  },
});

registerTS(() => createRequire(import.meta.url)('typescript') as never);

const repoRoot = join(import.meta.dirname, '../..');
const iconSpecifiers = collectIconSpecifiers(iconScanRoots(process.cwd(), repoRoot));
const rawIconSvg = createRawIconLoader({ repoRoot, iconsDir: kimiIconsDir(repoRoot) });
for (const specifier of iconSpecifiers) {
  if (specifier.includes('?raw')) {
    await mock.module(specifier, async () => ({ default: await rawIconSvg(specifier) }));
  } else {
    await mock.module(specifier, async () => {
      const { defineComponent } = await import('vue');
      return { default: defineComponent({ name: 'TestkitIconStub', render: () => null }) };
    });
  }
}
for (const specifier of [
  'markstream-vue/workers/katexRenderer.worker?worker&type=module',
  'markstream-vue/workers/mermaidParser.worker?worker&type=module',
]) {
  await mock.module(specifier, () => ({ default: class TestkitWorker {} }));
}

// Bun 1.5 honors `// @vitest-environment jsdom` and creates an isolated DOM per
// test file. Reuse it when present; files without the directive keep the old
// shared fallback so the desktop Bun leg behaves as before.
const domWindow = ((globalThis as UnknownRecord)['window'] as UnknownRecord | undefined) ??
  (new JSDOM('<!doctype html><html><body></body></html>', {
    url: 'http://localhost/',
    pretendToBeVisual: true,
  }).window as unknown as UnknownRecord);
const WINDOW_BOUND_KEYS: ReadonlySet<string> = new Set([
  'getComputedStyle',
  'requestAnimationFrame',
  'cancelAnimationFrame',
  'matchMedia',
]);
for (const key of [
  'window',
  'document',
  'navigator',
  'location',
  'history',
  'localStorage',
  'sessionStorage',
  'Event',
  'CustomEvent',
  'EventTarget',
  'UIEvent',
  'MouseEvent',
  'PointerEvent',
  'KeyboardEvent',
  'FocusEvent',
  'InputEvent',
  'DragEvent',
  'ClipboardEvent',
  'WheelEvent',
  'getComputedStyle',
  'requestAnimationFrame',
  'cancelAnimationFrame',
  'matchMedia',
  'innerWidth',
  'innerHeight',
  'outerWidth',
  'outerHeight',
  'scrollX',
  'scrollY',
  'devicePixelRatio',
] as const) {
  const value = domWindow[key];
  if (value === undefined) continue;
  try {
    Object.defineProperty(globalThis, key, {
      value:
        typeof value === 'function' && WINDOW_BOUND_KEYS.has(key)
          ? (value as (...args: unknown[]) => unknown).bind(domWindow)
          : value,
      configurable: true,
      writable: true,
    });
  } catch {}
}
for (const key of Object.getOwnPropertyNames(domWindow)) {
  if (key in globalThis) continue;
  const value = domWindow[key];
  if (typeof value !== 'function' && typeof value !== 'object') continue;
  try {
    Object.defineProperty(globalThis, key, { value, configurable: true, writable: true });
  } catch {}
}
(globalThis as UnknownRecord)['self'] = domWindow;

if ((globalThis as UnknownRecord)['matchMedia'] === undefined) {
  Object.defineProperty(globalThis, 'matchMedia', {
    value: () => ({
      matches: false,
      media: '',
      onchange: null,
      addEventListener: () => {},
      removeEventListener: () => {},
      addListener: () => {},
      removeListener: () => {},
      dispatchEvent: () => false,
    }),
    configurable: true,
    writable: true,
  });
}
if (domWindow['matchMedia'] === undefined) {
  Object.defineProperty(domWindow, 'matchMedia', {
    value: (globalThis as UnknownRecord)['matchMedia'],
    configurable: true,
    writable: true,
  });
}

class TestkitObserverStub {
  observe(): void {}
  unobserve(): void {}
  disconnect(): void {}
  takeRecords(): [] {
    return [];
  }
}
class TestkitIntersectionObserverStub extends TestkitObserverStub {
  readonly root = null;
  readonly rootMargin = '0px';
  readonly thresholds = [0];

  constructor(private readonly callback: IntersectionObserverCallback) {
    super();
  }

  override observe(target: Element): void {
    this.callback(
      [{ isIntersecting: true, intersectionRatio: 1, target } as IntersectionObserverEntry],
      this as unknown as IntersectionObserver,
    );
  }
}
for (const [key, value] of [
  ['ResizeObserver', TestkitObserverStub],
  ['IntersectionObserver', TestkitIntersectionObserverStub],
] as const) {
  if ((globalThis as UnknownRecord)[key] === undefined) {
    Object.defineProperty(globalThis, key, {
      value,
      configurable: true,
      writable: true,
    });
  }
}

// Bun 1.5 provides the Vitest API natively, so most shims are gone. Its
// vi.stubGlobal updates globalThis only; browser code under JSDOM reads
// window.<name>, and the tests rely on both views staying in sync.
const bunVi = vi as unknown as UnknownRecord;
const nativeStubGlobal = bunVi['stubGlobal'] as (name: string, value: unknown) => void;
const nativeUnstubAllGlobals = bunVi['unstubAllGlobals'] as () => void;
const savedWindowGlobals = new Map<string, PropertyDescriptor | undefined>();
bunVi['stubGlobal'] = (name: string, value: unknown): void => {
  if (!savedWindowGlobals.has(name)) {
    savedWindowGlobals.set(name, Object.getOwnPropertyDescriptor(domWindow, name));
  }
  nativeStubGlobal.call(vi, name, value);
  try {
    Object.defineProperty(domWindow, name, { value, configurable: true, writable: true });
  } catch {}
};
bunVi['unstubAllGlobals'] = (): void => {
  nativeUnstubAllGlobals.call(vi);
  for (const [name, descriptor] of savedWindowGlobals) {
    if (descriptor !== undefined) Object.defineProperty(domWindow, name, descriptor);
    else {
      try {
        delete domWindow[name];
      } catch {}
    }
  }
  savedWindowGlobals.clear();
};

function describeArgs(args: readonly unknown[]): string {
  return args.map((arg) => Bun.inspect(arg, { colors: false, depth: 4 })).join(', ');
}

function callArguments(received: unknown): unknown[][] | undefined {
  const mock = (received as { mock?: { calls?: unknown[][] } } | null)?.mock;
  return Array.isArray(mock?.calls) ? mock.calls : undefined;
}

expect.extend({
  toHaveBeenCalledExactlyOnceWith(received: unknown, ...expected: unknown[]) {
    const calls = callArguments(received);
    if (calls === undefined) {
      return { pass: false, message: () => 'expected a mock or spy function' };
    }
    const wanted = describeArgs(expected);
    if (calls.length !== 1) {
      return {
        pass: false,
        message: () =>
          `expected the mock to be called exactly once with ${wanted}, but it was called ${calls.length} time(s)`,
      };
    }
    let matched = true;
    try {
      expect(received).toHaveBeenCalledWith(...expected);
    } catch {
      matched = false;
    }
    return {
      pass: matched,
      message: () =>
        matched
          ? `expected the mock not to have been called with ${wanted}`
          : `expected the mock to be called with ${wanted}, but it was called with ${describeArgs(calls[0] ?? [])}`,
    };
  },
  toHaveBeenCalledBefore(received: unknown, other: unknown) {
    const calls = callArguments(received);
    const otherCalls = callArguments(other);
    if (calls === undefined || otherCalls === undefined) {
      return { pass: false, message: () => 'expected two mock or spy functions' };
    }
    const own = (received as { mock?: { calls?: unknown[]; invocationCallOrder?: number[] } }).mock;
    const rival = (other as { mock?: { calls?: unknown[]; invocationCallOrder?: number[] } }).mock;
    const first = calls.length > 0;
    const rivalFirst = otherCalls.length > 0;
    if (!first || !rivalFirst) {
      return {
        pass: false,
        message: () =>
          `expected both mocks to have been called, but ${
            first ? 'the second' : 'the first'
          } was never called`,
      };
    }
    const ownOrder = own?.invocationCallOrder?.[0];
    const rivalOrder = rival?.invocationCallOrder?.[0];
    if (ownOrder === undefined || rivalOrder === undefined) {
      return {
        pass: false,
        message: () => 'expected both mocks to record an invocation call order',
      };
    }
    return {
      pass: ownOrder < rivalOrder,
      message: () =>
        ownOrder < rivalOrder
          ? 'expected the mock not to have been called before the other mock'
          : 'expected the mock to have been called before the other mock',
    };
  },
});
