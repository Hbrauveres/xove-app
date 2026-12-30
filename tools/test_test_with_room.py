"""python3 -m unittest discover tools"""
import base64
import hashlib
import hmac
import json
import unittest
from unittest.mock import patch

import test_with_room


def read(part):
    return base64.urlsafe_b64decode(part + "=" * (-len(part) % 4))


class Token(unittest.TestCase):
    def test_lets_one_person_into_one_room_for_an_hour(self):
        with patch.object(test_with_room.time, "time", return_value=1000):
            head, says, signature = test_with_room.token("a-key", "a-made-up-secret", "ME", "A").split(".")
        self.assertEqual(read(signature), hmac.new(b"a-made-up-secret", f"{head}.{says}".encode(), hashlib.sha256).digest())
        says = json.loads(read(says))
        self.assertEqual((says["iss"], says["sub"], says["exp"]), ("a-key", "ME", 4600))
        self.assertEqual(says["video"]["room"], "A")


class Server(unittest.TestCase):
    def test_stops_its_own_server_even_when_the_command_breaks(self):
        with patch.object(test_with_room.subprocess, "run") as run, \
                patch.object(test_with_room.http.client, "HTTPConnection"), \
                patch.object(test_with_room.sys, "argv", ["it", "a-command"]):
            started = run.return_value
            started.stdout = "its-id\n"
            run.side_effect = [started, OSError("broken"), started]
            with self.assertRaises(OSError):
                test_with_room.main()
        first, command, last = (call.args[0] for call in run.call_args_list)
        self.assertEqual(command, ["a-command"])
        self.assertEqual(last[-1], "its-id")
        # The secret is in no command, which other programs can read.
        secret = json.loads(run.call_args_list[0].kwargs["env"]["LIVEKIT_CONFIG"])["keys"]
        self.assertFalse(any(one in " ".join(first) for one in secret.values()))


if __name__ == "__main__":
    unittest.main()
