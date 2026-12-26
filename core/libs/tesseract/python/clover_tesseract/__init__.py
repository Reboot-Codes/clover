"""Python SDK for C.L.O.V.E.R. applications built on core/libs/tesseract."""

from __future__ import annotations

import json
import os
import threading
from pathlib import Path
from typing import Any, Callable, Dict, List, Optional

from . import polaris
from .polaris import PolarisHandler, PolarisNode, compile_polaris_tree


class TesseractStorageHelper:
    """Per-app storage & entitlement helpers backed by `/clover/{data,config,cache}` or `CLOVER_*` env."""

    def __init__(self, paths: Dict[str, str], entitlements: List[str]) -> None:
        self.data_dir = paths["data_dir"]
        self.config_dir = paths["config_dir"]
        self.cache_dir = paths["cache_dir"]
        self.credentials_file = paths["credentials_file"]
        self._entitlements = entitlements

    def data_path(self, rel: str) -> Path:
        return Path(self.data_dir) / rel

    def config_path(self, rel: str) -> Path:
        return Path(self.config_dir) / rel

    def cache_path(self, rel: str) -> Path:
        return Path(self.cache_dir) / rel

    def has_entitlement(self, scope: str) -> bool:
        for granted in self._entitlements:
            if granted == "*" or granted == scope:
                return True
            if granted.endswith(":*"):
                prefix = granted[:-2]
                if scope == prefix or scope.startswith(f"{prefix}:"):
                    return True
        return False

    def load_json(self, filename: str) -> Any:
        return json.loads(self.config_path(filename).read_text(encoding="utf-8"))

    def save_json(self, filename: str, value: Any) -> None:
        Path(self.config_dir).mkdir(parents=True, exist_ok=True)
        self.config_path(filename).write_text(
            json.dumps(value, indent=2), encoding="utf-8"
        )


class _ZenohNamespace:
    def __init__(self, native: Any) -> None:
        self._native = native

    def put(self, key_expr: str, payload: Any) -> None:
        raw = payload if isinstance(payload, str) else json.dumps(payload)
        self._native.zenoh_put(key_expr, raw)

    def query(
        self, key_expr: str, payload: Optional[str] = None, timeout_ms: int = 3000
    ) -> List[tuple[str, str]]:
        return self._native.zenoh_query(key_expr, payload, timeout_ms)

    def subscribe(
        self, key_expr: str, handler: Callable[[str, str], Any]
    ) -> Callable[[], None]:
        sub_id = self._native.open_zenoh_subscription(key_expr)
        stop = threading.Event()

        def _worker() -> None:
            while not stop.is_set():
                sample = self._native.next_zenoh_sample(sub_id)
                if sample is None:
                    break
                handler(sample[0], sample[1])

        threading.Thread(target=_worker, daemon=True).start()

        def _unsubscribe() -> None:
            stop.set()
            self._native.close_zenoh_subscription(sub_id)

        return _unsubscribe


class _UrlNamespace:
    def __init__(self, native: Any, zenoh: _ZenohNamespace, hub_prefix: str, app_id: str) -> None:
        self._native = native
        self._zenoh = zenoh
        self._hub_prefix = hub_prefix
        self._app_id = app_id

    def open(self, url: str) -> None:
        self._native.open_url(url)

    def register(self, patterns: List[str]) -> None:
        self._native.register_url_handlers(patterns)

    def on_open(self, handler: Callable[[Dict[str, Any]], Any]) -> Callable[[], None]:
        topic = f"{self._hub_prefix}/appdaemon/apps/{self._app_id}/open-url"
        return self._zenoh.subscribe(topic, lambda _k, p: handler(json.loads(p)))


class _ModulesNamespace:
    def __init__(self, native: Any) -> None:
        self._native = native

    def list(self) -> Any:
        return json.loads(self._native.list_modules_json())

    def get(self, module_id: str) -> Any:
        return json.loads(self._native.get_module_json(module_id))

    def sense(self, module_id: str, component_id: str) -> Any:
        return json.loads(self._native.sense_component_json(module_id, component_id))

    def command(self, module_id: str, component_id: str, target: Any) -> None:
        self._native.command_component_json(module_id, component_id, json.dumps(target))


class _GesturesNamespace:
    def __init__(self, native: Any) -> None:
        self._native = native

    def list(self) -> Any:
        return json.loads(self._native.list_gestures_json())

    def active(self) -> Any:
        return json.loads(self._native.active_gestures_json())

    def begin(
        self,
        name: str,
        priority: int = 10,
        speed: float = 1.0,
        intensity: float = 1.0,
        repeat: bool = False,
    ) -> Any:
        cmd = {
            "name": name,
            "command": {
                "Begin": {
                    "priority": priority,
                    "speed": speed,
                    "intensity": intensity,
                    "repeat": repeat,
                }
            },
        }
        return json.loads(self._native.send_gesture_update_json(json.dumps(cmd)))

    def pause(self, name: str) -> Any:
        return json.loads(
            self._native.send_gesture_update_json(json.dumps({"name": name, "command": "Pause"}))
        )

    def resume(self, name: str) -> Any:
        return json.loads(
            self._native.send_gesture_update_json(json.dumps({"name": name, "command": "Resume"}))
        )

    def end(self, name: str) -> Any:
        return json.loads(
            self._native.send_gesture_update_json(json.dumps({"name": name, "command": "End"}))
        )


class _ManageNamespace:
    def __init__(self, native: Any) -> None:
        self._native = native

    def list_apps(self) -> Any:
        return json.loads(self._native.list_apps_json())

    def control_app(self, app_id: str, action: str, activity: Optional[str] = None) -> None:
        self._native.control_app(app_id, action, activity)

    def list_nodes(self) -> Any:
        return json.loads(self._native.list_nodes_json())

    def restart_node(self, node_id: str = "@master") -> Any:
        return json.loads(self._native.restart_node_json(node_id))

    def list_themes(self) -> Any:
        return json.loads(self._native.list_themes_json())


class TesseractApp:
    """Connected Clover application instance returned by `Tesseract().connect()`."""

    def __init__(self, native: Any) -> None:
        self._native = native
        self.credentials: Dict[str, Any] = json.loads(native.credentials_json())
        self.storage = TesseractStorageHelper(
            native.storage_paths(),
            self.credentials.get("entitlements", []),
        )
        hub_prefix = f"com/reboot-codes/clover/hub/{self.credentials['instance_id']}"
        self.zenoh = _ZenohNamespace(native)
        self.url = _UrlNamespace(native, self.zenoh, hub_prefix, self.credentials["app_id"])
        self.modules = _ModulesNamespace(native)
        self.gestures = _GesturesNamespace(native)
        self.manage = _ManageNamespace(native)
        self._ui_handlers: Dict[str, PolarisHandler] = {}
        self._ui_loop_started = False

    def ui(self, tree: PolarisNode) -> None:
        """Publishes a Polaris widget tree and dispatches widget events to attached handlers."""
        abi, handlers = compile_polaris_tree(tree)
        self._ui_handlers = handlers
        if not self._ui_loop_started and handlers:
            self._ui_loop_started = True
            threading.Thread(target=self._run_polaris_loop, daemon=True).start()
        self._native.publish_polaris_tree_json(json.dumps(abi))

    def _run_polaris_loop(self) -> None:
        while True:
            raw = self._native.next_polaris_event_json()
            if raw is None:
                break
            evt = json.loads(raw)
            handler = self._ui_handlers.get(evt.get("node_id", ""))
            if handler is not None:
                handler(evt)


class Tesseract:
    """Primary entrypoint for Clover applications in Python."""

    @staticmethod
    def storage() -> TesseractStorageHelper:
        paths = {
            "data_dir": os.environ.get("CLOVER_DATA_DIR", "/clover/data"),
            "config_dir": os.environ.get("CLOVER_CONFIG_DIR", "/clover/config"),
            "cache_dir": os.environ.get("CLOVER_CACHE_DIR", "/clover/cache"),
            "credentials_file": os.environ.get(
                "CLOVER_CREDENTIALS_FILE", "/clover/credentials.json"
            ),
        }
        entitlements: List[str] = []
        creds_path = Path(paths["credentials_file"])
        if creds_path.exists():
            entitlements = json.loads(creds_path.read_text(encoding="utf-8")).get(
                "entitlements", []
            )
        return TesseractStorageHelper(paths, entitlements)

    def connect(self, credentials: Optional[Dict[str, Any]] = None) -> TesseractApp:
        from . import _native

        raw = json.dumps(credentials) if credentials is not None else None
        return TesseractApp(_native.connect(raw))


__all__ = [
    "Tesseract",
    "TesseractApp",
    "TesseractStorageHelper",
    "polaris",
]
