import type { MarkdownOptions } from '@moonshot-ai/pi-tui';

let renderLatex = true;

export function setMarkdownRenderLatex(value: boolean): void {
  renderLatex = value;
}

export function createMarkdownOptions(): MarkdownOptions {
  return { renderLatex };
}

export type MermaidRenderMode = 'off' | 'final';

let mermaidMode: MermaidRenderMode = 'final';

export function setMarkdownMermaidMode(mode: MermaidRenderMode): void {
  mermaidMode = mode;
}

export function getMarkdownMermaidMode(): MermaidRenderMode {
  return mermaidMode;
}

export type ToolResultMarkdownMode = 'markdown' | 'plain';

let toolResultMarkdownMode: ToolResultMarkdownMode = 'markdown';

export function setToolResultMarkdownMode(mode: ToolResultMarkdownMode): void {
  toolResultMarkdownMode = mode;
}

export function getToolResultMarkdownMode(): ToolResultMarkdownMode {
  return toolResultMarkdownMode;
}

export function shouldRenderToolResultsAsMarkdown(): boolean {
  return toolResultMarkdownMode === 'markdown';
}

let altScreenActive = false;

export function setMarkdownAltScreenActive(active: boolean): void {
  altScreenActive = active;
}

export function isMarkdownAltScreenActive(): boolean {
  return altScreenActive;
}

let renderRequester: () => void = () => {};

export function setMarkdownRenderRequester(request: () => void): void {
  renderRequester = request;
}

export function requestMarkdownRender(): void {
  renderRequester();
}
