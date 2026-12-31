import type { FitAddon } from '@xterm/addon-fit';
import type { Terminal } from '@xterm/xterm';

export interface TerminalInstance {
  term: Terminal;
  fit: FitAddon;
}

const instances = new Map<string, { instance: TerminalInstance; owner: symbol | null }>();
const moving = new Set<string>();

export function selectAllTerminalIn(target: Element): boolean {
  for (const { instance } of instances.values()) {
    const el = instance.term.element;
    if (el?.contains(target)) {
      instance.term.selectAll();
      return true;
    }
  }
  return false;
}

export function registerTerminalInstance(id: string, instance: TerminalInstance, owner: symbol): void {
  instances.set(id, { instance, owner });
}

export function markTerminalInstanceMoving(id: string): void {
  if (instances.has(id)) moving.add(id);
}

/** A close can interrupt a move between Vue unmount and the destination mounting. */
export function discardTerminalInstance(id: string): void {
  takePreparedTerminal(id)?.term.dispose();
  moving.delete(id);
  const entry = instances.get(id);
  if (entry?.owner === null) {
    instances.delete(id);
    entry.instance.term.dispose();
  }
}

export function adoptTerminalInstance(id: string, owner: symbol): TerminalInstance | null {
  if (!moving.delete(id)) return null;
  const entry = instances.get(id);
  if (entry === undefined) return null;
  entry.owner = owner;
  return entry.instance;
}

export function releaseTerminalInstance(id: string, owner: symbol): boolean {
  const entry = instances.get(id);
  if (entry === undefined || entry.owner !== owner) return false;
  if (moving.has(id)) {
    entry.owner = null;
    return false;
  }
  instances.delete(id);
  return true;
}
const prepared = new Map<string, TerminalInstance>();

export function prepareTerminalInstance(id: string, instance: TerminalInstance): void {
  prepared.set(id, instance);
}

export function takePreparedTerminal(id: string): TerminalInstance | undefined {
  const instance = prepared.get(id);
  prepared.delete(id);
  return instance;
}
