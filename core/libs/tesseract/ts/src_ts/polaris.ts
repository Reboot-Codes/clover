/**
 * Polaris ABI widget types and declarative builders with automatic event handlers.
 */

export type PolarisUiEventKind = 'click' | 'toggle_changed' | 'slider_changed' | 'text_submit';

export interface PolarisUiEvent {
  app_id: string;
  node_id: string;
  kind: PolarisUiEventKind;
  value?: string;
}

export type PolarisHandler = (event: PolarisUiEvent) => void | Promise<void>;

export interface PolarisNodeBase {
  id: string;
  /** Local callback attached to interactive widgets; automatically registered by `app.ui(tree)`. */
  _handler?: PolarisHandler;
}

export interface PolarisColumn extends PolarisNodeBase {
  type: 'column';
  spacing?: number;
  children: PolarisNode[];
}

export interface PolarisRow extends PolarisNodeBase {
  type: 'row';
  spacing?: number;
  children: PolarisNode[];
}

export interface PolarisPadding extends PolarisNodeBase {
  type: 'padding';
  all: number;
  child: PolarisNode;
}

export interface PolarisStack extends PolarisNodeBase {
  type: 'stack';
  children: PolarisNode[];
}

export interface PolarisScroll extends PolarisNodeBase {
  type: 'scroll';
  child: PolarisNode;
}

export interface PolarisText extends PolarisNodeBase {
  type: 'text';
  text: string;
  size?: number;
  muted?: boolean;
}

export interface PolarisButton extends PolarisNodeBase {
  type: 'button';
  label: string;
  disabled?: boolean;
}

export interface PolarisToggle extends PolarisNodeBase {
  type: 'toggle';
  label: string;
  value: boolean;
}

export interface PolarisSlider extends PolarisNodeBase {
  type: 'slider';
  min: number;
  max: number;
  step?: number;
  value: number;
}

export interface PolarisTextField extends PolarisNodeBase {
  type: 'text_field';
  placeholder: string;
  value: string;
}

export interface PolarisProgressBar extends PolarisNodeBase {
  type: 'progress_bar';
  value: number;
}

export type BadgeTone = 'neutral' | 'ok' | 'warn' | 'error';

export interface PolarisStatusBadge extends PolarisNodeBase {
  type: 'status_badge';
  label: string;
  tone?: BadgeTone;
}

export interface PolarisSpacer extends PolarisNodeBase {
  type: 'spacer';
  flex?: number;
}

export interface PolarisImageView extends PolarisNodeBase {
  type: 'image_view';
  uri: string;
}

export interface PolarisCanvasView extends PolarisNodeBase {
  type: 'canvas_view';
}

export interface PolarisStreamView extends PolarisNodeBase {
  type: 'stream_view';
  stream_id: string;
}

export type PolarisNode =
  | PolarisColumn
  | PolarisRow
  | PolarisPadding
  | PolarisStack
  | PolarisScroll
  | PolarisText
  | PolarisButton
  | PolarisToggle
  | PolarisSlider
  | PolarisTextField
  | PolarisProgressBar
  | PolarisStatusBadge
  | PolarisSpacer
  | PolarisImageView
  | PolarisCanvasView
  | PolarisStreamView;

export const Polaris = {
  column(id: string, children: PolarisNode[], spacing = 4): PolarisColumn {
    return { type: 'column', id, spacing, children };
  },
  row(id: string, children: PolarisNode[], spacing = 4): PolarisRow {
    return { type: 'row', id, spacing, children };
  },
  padding(id: string, all: number, child: PolarisNode): PolarisPadding {
    return { type: 'padding', id, all, child };
  },
  stack(id: string, children: PolarisNode[]): PolarisStack {
    return { type: 'stack', id, children };
  },
  scroll(id: string, child: PolarisNode): PolarisScroll {
    return { type: 'scroll', id, child };
  },
  text(id: string, text: string, opts?: { size?: number; muted?: boolean }): PolarisText {
    return { type: 'text', id, text, size: opts?.size, muted: opts?.muted };
  },
  button(id: string, label: string, onPress?: PolarisHandler, disabled = false): PolarisButton {
    return { type: 'button', id, label, disabled, _handler: onPress };
  },
  toggle(id: string, label: string, value: boolean, onChange?: PolarisHandler): PolarisToggle {
    return { type: 'toggle', id, label, value, _handler: onChange };
  },
  slider(
    id: string,
    value: number,
    opts?: { min?: number; max?: number; step?: number; onChange?: PolarisHandler },
  ): PolarisSlider {
    return {
      type: 'slider',
      id,
      min: opts?.min ?? 0,
      max: opts?.max ?? 1,
      step: opts?.step ?? 0.1,
      value,
      _handler: opts?.onChange,
    };
  },
  textField(id: string, placeholder: string, value = '', onSubmit?: PolarisHandler): PolarisTextField {
    return { type: 'text_field', id, placeholder, value, _handler: onSubmit };
  },
  progressBar(id: string, value: number): PolarisProgressBar {
    return { type: 'progress_bar', id, value };
  },
  statusBadge(id: string, label: string, tone: BadgeTone = 'neutral'): PolarisStatusBadge {
    return { type: 'status_badge', id, label, tone };
  },
  spacer(id: string, flex = 1): PolarisSpacer {
    return { type: 'spacer', id, flex };
  },
  imageView(id: string, uri: string): PolarisImageView {
    return { type: 'image_view', id, uri };
  },
  canvasView(id: string): PolarisCanvasView {
    return { type: 'canvas_view', id };
  },
  streamView(id: string, streamId: string): PolarisStreamView {
    return { type: 'stream_view', id, stream_id: streamId };
  },
};

/**
 * Extracts all `_handler` callbacks from a Polaris tree keyed by `node.id` and
 * returns a clean JSON-serializable ABI tree without callback properties.
 */
export function compilePolarisTree(
  node: PolarisNode,
  handlers: Map<string, PolarisHandler>,
): Record<string, unknown> {
  if (node._handler) {
    handlers.set(node.id, node._handler);
  }
  const clone: Record<string, unknown> = {};
  for (const [k, v] of Object.entries(node)) {
    if (k === '_handler' || v === undefined) continue;
    if (k === 'children' && Array.isArray(v)) {
      clone[k] = v.map((c) => compilePolarisTree(c as PolarisNode, handlers));
    } else if (k === 'child' && v && typeof v === 'object') {
      clone[k] = compilePolarisTree(v as PolarisNode, handlers);
    } else {
      clone[k] = v;
    }
  }
  return clone;
}
