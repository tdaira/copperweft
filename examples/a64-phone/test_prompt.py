"""Offline tests for the A64 dock's intent selector."""

import io
import json
import os
import unittest
from unittest.mock import patch

import prompt


class PromptTests(unittest.TestCase):
    @patch.dict(os.environ, {"OPENAI_API_KEY": "fake"})
    @patch("urllib.request.urlopen")
    def test_api(self, send):
        for variant in prompt.SIZES:
            response = {
                "status": "completed",
                "output": [
                    {
                        "type": "message",
                        "content": [
                            {
                                "type": "output_text",
                                "text": json.dumps({"variant": variant}),
                            }
                        ],
                    }
                ],
            }
            send.return_value = io.BytesIO(json.dumps(response).encode())
            os.environ["OPENAI_API_KEY"] = "fake"
            self.assertEqual(prompt.select("スマホ基板"), variant)
            body = json.loads(send.call_args.args[0].data)
            self.assertEqual(body["model"], "gpt-6.3-astra")
            self.assertFalse(body["store"])
            self.assertTrue(body["text"]["format"]["strict"])
            self.assertNotIn("fake", str(body))

    @patch.dict(os.environ, {"OPENAI_API_KEY": ""})
    @patch("prompt.from_codex")
    def test_reject(self, codex):
        for value in [
            {"variant": "unsupported"},
            {"variant": "compact", "cmd": "echo"},
            {"variant": "unknown"},
            None,
        ]:
            codex.return_value = value
            with self.assertRaises(SystemExit):
                prompt.select("A64 6層")

    @patch.dict(os.environ, {"OPENAI_API_KEY": ""})
    @patch("prompt.from_codex", side_effect=RuntimeError("no access"))
    def test_no_fallback_when_astra_is_unavailable(self, codex):
        with self.assertRaisesRegex(SystemExit, "no access"):
            prompt.select("Allwinner A64、タッチパネル付きスマホの小型12層基板を生成")
