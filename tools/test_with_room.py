"""Runs a command beside a video server of its own, which stops with it: ./run test-share.

The command gets XOVE_TEST_LIVEKIT_URL and, for each room and person the tests name, a token: XOVE_TEST_<room>_<who>.
"""
import base64
import hashlib
import hmac
import http.client
import json
import os
import secrets
import subprocess
import sys
import time

IMAGE = os.environ.get("XOVE_TEST_LIVEKIT_IMAGE", "livekit/livekit-server:v1.13.7")
PORT, TCP, UDP = 17890, 17891, 17892
ROOMS, PEOPLE = "ABCDEFGHIJKL", ("ME", "FRIEND")


def token(key: str, secret: str, who: str, room: str) -> str:
    """What LiveKit asks for: signed, for one person in one room."""

    def part(what: bytes) -> str:
        return base64.urlsafe_b64encode(what).rstrip(b"=").decode()

    can = {"roomJoin": True, "room": room, "canPublish": True, "canSubscribe": True}
    now = int(time.time())
    says = {"iss": key, "sub": who, "nbf": now - 10, "exp": now + 3600, "video": can}
    body = ".".join(part(json.dumps(one).encode()) for one in ({"alg": "HS256", "typ": "JWT"}, says))
    return body + "." + part(hmac.new(secret.encode(), body.encode(), hashlib.sha256).digest())


def main() -> int:
    key, secret = "test" + secrets.token_hex(4), secrets.token_hex(24)
    # In a variable, and not said in the command, which other programs can read.
    config = json.dumps({
        "port": PORT,
        "rtc": {"tcp_port": TCP, "udp_port": UDP, "use_external_ip": False, "node_ip": "127.0.0.1"},
        "keys": {key: secret},
    })
    ports = [f"-p127.0.0.1:{PORT}:{PORT}", f"-p127.0.0.1:{TCP}:{TCP}", f"-p127.0.0.1:{UDP}:{UDP}/udp"]
    server = subprocess.run(
        ["docker", "run", "--detach", "--rm", *ports, "--env", "LIVEKIT_CONFIG", IMAGE],
        env={**os.environ, "LIVEKIT_CONFIG": config}, check=True, capture_output=True, text=True,
    ).stdout.strip()
    try:
        for _ in range(100):
            try:
                door = http.client.HTTPConnection("127.0.0.1", PORT, timeout=1)
                door.request("GET", "/")
                door.getresponse()
                break
            except (OSError, http.client.HTTPException):
                time.sleep(0.1)
        given = {f"XOVE_TEST_{room}_{who}": token(key, secret, who, room) for room in ROOMS for who in PEOPLE}
        given["XOVE_TEST_LIVEKIT_URL"] = f"ws://127.0.0.1:{PORT}"
        # Windows' programs get only the variables named here.
        passed = ":".join(filter(None, [*given, os.environ.get("WSLENV")]))
        return subprocess.run(sys.argv[1:], env={**os.environ, **given, "WSLENV": passed}).returncode
    finally:
        subprocess.run(["docker", "stop", "--time", "2", server], check=True, capture_output=True)


if __name__ == "__main__":
    sys.exit(main())
