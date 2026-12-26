import json
import os
import tempfile
import unittest
from pathlib import Path

from clover_tesseract import Tesseract, polaris


class TestTesseractPythonSdk(unittest.TestCase):
    def test_polaris_tree_compilation_and_handler(self) -> None:
        clicked = []
        tree = polaris.Column(
            id="root",
            children=[
                polaris.Text(id="title", text="Hello Python"),
                polaris.Button(
                    id="btn-1",
                    label="Press",
                    handler=lambda evt: clicked.append(evt["node_id"]),
                ),
            ],
        )
        abi, handlers = polaris.compile_polaris_tree(tree)
        self.assertEqual(abi["type"], "column")
        self.assertIn("btn-1", handlers)
        self.assertNotIn("handler", json.dumps(abi))
        handlers["btn-1"]({"node_id": "btn-1", "kind": "click"})
        self.assertEqual(clicked, ["btn-1"])

    def test_storage_from_env_and_entitlements(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            creds = root / "credentials.json"
            creds.write_text(
                json.dumps(
                    {
                        "instance_id": "inst-1",
                        "app_id": "com.example.py",
                        "auth_id": "app-com.example.py",
                        "api_key": "secret",
                        "zenoh_endpoint": "tcp/127.0.0.1:6699",
                        "entitlements": ["modules:sense:*", "net:internet"],
                    }
                ),
                encoding="utf-8",
            )
            os.environ["CLOVER_DATA_DIR"] = str(root / "data")
            os.environ["CLOVER_CONFIG_DIR"] = str(root / "config")
            os.environ["CLOVER_CACHE_DIR"] = str(root / "cache")
            os.environ["CLOVER_CREDENTIALS_FILE"] = str(creds)

            storage = Tesseract.storage()
            self.assertTrue(storage.has_entitlement("modules:sense:imu"))
            self.assertFalse(storage.has_entitlement("modules:command:blinkie"))
            storage.save_json("settings.json", {"ok": True})
            self.assertEqual(storage.load_json("settings.json")["ok"], True)


if __name__ == "__main__":
    unittest.main()
