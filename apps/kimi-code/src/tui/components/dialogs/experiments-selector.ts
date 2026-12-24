import type { TuiMouseEvent, TuiMouseEventResult } from '@moonshot-ai/pi-tui';
import { DOM_ELEMENT, type Box, type DomComponent } from '@moonshot-ai/pi-tui/dom';

import { AlignedExperimentsSelectorComponent } from './experiments-selector-aligned';
import { LegacyExperimentsSelectorComponent } from './experiments-selector-legacy';
import type {
  ExperimentalFeatureDraftChange,
  ExperimentsSelectorOptions,
} from './experiments-selector-types';

export type { ExperimentalFeatureDraftChange, ExperimentsSelectorOptions };

export class ExperimentsSelectorComponent implements DomComponent {
  private readonly legacy: LegacyExperimentsSelectorComponent;
  private readonly aligned: AlignedExperimentsSelectorComponent;
  private alignedMode = false;

  constructor(opts: ExperimentsSelectorOptions) {
    this.legacy = new LegacyExperimentsSelectorComponent(opts);
    this.aligned = new AlignedExperimentsSelectorComponent(opts);
  }

  private get active(): LegacyExperimentsSelectorComponent | AlignedExperimentsSelectorComponent {
    return this.alignedMode ? this.aligned : this.legacy;
  }

  get focused(): boolean {
    return this.active.focused;
  }

  set focused(value: boolean) {
    if (value) this.alignedMode = true;
    this.active.focused = value;
  }

  invalidate(): void {
    this.legacy.invalidate();
    this.aligned.invalidate();
  }

  handleInput(data: string): void {
    this.active.handleInput(data);
  }

  handleMouse(event: TuiMouseEvent): TuiMouseEventResult | undefined {
    return this.alignedMode ? this.aligned.handleMouse(event) : this.legacy.handleMouse(event);
  }

  render(width: number): string[] {
    return this.active.render(width);
  }

  [DOM_ELEMENT](): Box {
    return this.aligned[DOM_ELEMENT]();
  }
}
