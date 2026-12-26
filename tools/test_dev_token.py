"""python3 -m unittest discover tools"""
import base64
import hashlib
import hmac
import json
import unittest
from importlib.machinery import SourceFileLoader
from importlib.util import module_from_spec, spec_from_loader
from pathlib import Path

loader = SourceFileLoader("dev_token", str(Path(__file__).parent / "dev-token"))
module = module_from_spec(spec_from_loader("dev_token", loader))
loader.exec_module(module)
token = module.token
LOCAL = {"LIVEKIT_URL": "ws://localhost:7880", "LIVEKIT_API_KEY": "a-key", "LIVEKIT_API_SECRET": "a-made-up-secret"}


def read(part):
    return base64.urlsafe_b64decode(part + "=" * (-len(part) % 4))


class DevToken(unittest.TestCase):
    def test_joins_the_room_for_an_hour_and_nothing_else(self):
        head, claims, signature = token(LOCAL, 1000).split(".")
        self.assertEqual(read(signature), hmac.new(b"a-made-up-secret", f"{head}.{claims}".encode(), hashlib.sha256).digest())
        claims = json.loads(read(claims))
        self.assertEqual((claims["iss"], claims["exp"]), ("a-key", 4600))
        self.assertEqual(claims["video"], {"roomJoin": True, "room": "xove", "canPublish": False,
                                           "canPublishData": False, "canSubscribe": False})

    def test_refuses_another_servers_keys(self):
        for url in ("wss://rtc.example", "ws://localhost.example", ""):
            with self.assertRaisesRegex(ValueError, "LIVEKIT_URL"):
                token({**LOCAL, "LIVEKIT_URL": url}, 1000)

    def test_says_which_keys_are_missing(self):
        with self.assertRaisesRegex(ValueError, "LIVEKIT_API_SECRET"):
            token({**LOCAL, "LIVEKIT_API_SECRET": ""}, 1000)


if __name__ == "__main__":
    unittest.main()
