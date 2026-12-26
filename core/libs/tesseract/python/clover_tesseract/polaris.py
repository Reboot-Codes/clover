"""Polaris ABI widget types and declarative builders with automatic event handlers."""

from __future__ import annotations

from dataclasses import dataclass, field
from typing import Any, Callable, Dict, List, Optional

PolarisHandler = Callable[[Dict[str, Any]], Any]


@dataclass
class PolarisNode:
    """Base Polaris widget node with optional automatic event callback."""

    id: str
    type: str
    handler: Optional[PolarisHandler] = field(default=None, repr=False, kw_only=True)

    def to_abi(self, handlers: Dict[str, PolarisHandler]) -> Dict[str, Any]:
        if self.handler is not None:
            handlers[self.id] = self.handler
        out: Dict[str, Any] = {"type": self.type, "id": self.id}
        for k, v in self.__dict__.items():
            if k in ("id", "type", "handler") or v is None:
                continue
            if k == "children":
                out[k] = [c.to_abi(handlers) for c in v]
            elif k == "child":
                out[k] = v.to_abi(handlers)
            else:
                out[k] = v
        return out


@dataclass
class Column(PolarisNode):
    children: List[PolarisNode] = field(default_factory=list)
    spacing: float = 4.0
    type: str = field(default="column", init=False)


@dataclass
class Row(PolarisNode):
    children: List[PolarisNode] = field(default_factory=list)
    spacing: float = 4.0
    type: str = field(default="row", init=False)


@dataclass
class Padding(PolarisNode):
    all: float = 4.0
    child: PolarisNode = field(default_factory=lambda: Spacer(id="_empty"))
    type: str = field(default="padding", init=False)


@dataclass
class Stack(PolarisNode):
    children: List[PolarisNode] = field(default_factory=list)
    type: str = field(default="stack", init=False)


@dataclass
class Scroll(PolarisNode):
    child: PolarisNode = field(default_factory=lambda: Spacer(id="_empty"))
    type: str = field(default="scroll", init=False)


@dataclass
class Text(PolarisNode):
    text: str = ""
    size: Optional[float] = None
    muted: bool = False
    type: str = field(default="text", init=False)


@dataclass
class Button(PolarisNode):
    label: str = ""
    disabled: bool = False
    type: str = field(default="button", init=False)


@dataclass
class Toggle(PolarisNode):
    label: str = ""
    value: bool = False
    type: str = field(default="toggle", init=False)


@dataclass
class Slider(PolarisNode):
    value: float = 0.0
    min: float = 0.0
    max: float = 1.0
    step: float = 0.1
    type: str = field(default="slider", init=False)


@dataclass
class TextField(PolarisNode):
    placeholder: str = ""
    value: str = ""
    type: str = field(default="text_field", init=False)


@dataclass
class ProgressBar(PolarisNode):
    value: float = 0.0
    type: str = field(default="progress_bar", init=False)


@dataclass
class StatusBadge(PolarisNode):
    label: str = ""
    tone: str = "neutral"
    type: str = field(default="status_badge", init=False)


@dataclass
class Spacer(PolarisNode):
    flex: float = 1.0
    type: str = field(default="spacer", init=False)


@dataclass
class ImageView(PolarisNode):
    uri: str = ""
    type: str = field(default="image_view", init=False)


@dataclass
class CanvasView(PolarisNode):
    type: str = field(default="canvas_view", init=False)


@dataclass
class StreamView(PolarisNode):
    stream_id: str = ""
    type: str = field(default="stream_view", init=False)


def compile_polaris_tree(
    node: PolarisNode,
) -> tuple[Dict[str, Any], Dict[str, PolarisHandler]]:
    handlers: Dict[str, PolarisHandler] = {}
    abi = node.to_abi(handlers)
    return abi, handlers
