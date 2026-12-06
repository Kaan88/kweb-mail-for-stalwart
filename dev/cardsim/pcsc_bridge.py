#!/usr/bin/env python3
"""Serves a PC/SC card (for example Nitrokey's opcard-rs behind vsmartcard's vpcd) with the framing of
CardServer.java, so `kweb card ...`, the core's tests and the app's debug transport can reach it over TCP.

Per connection, repeated: a 4-byte big-endian length N, then N bytes of a command APDU; the answer is a 4-byte length
and the response (data + SW). N = 0 resets the card and answers with its ATR. Logs INS and SW only, never data.

    pip install pyscard
    python3 dev/cardsim/pcsc_bridge.py [port] [reader-substring]     # default 35964, the first reader
"""
import socket
import struct
import sys

from smartcard.System import readers
from smartcard.scard import SCARD_RESET_CARD

PORT = int(sys.argv[1]) if len(sys.argv) > 1 else 35964
WANT = sys.argv[2] if len(sys.argv) > 2 else ""


def card():
    rs = [r for r in readers() if WANT in str(r)]
    if not rs:
        sys.exit(f"no reader matching {WANT!r}: {readers()}")
    c = rs[0].createConnection()
    c.connect()
    return c


def read_exact(s, n):
    out = b""
    while len(out) < n:
        chunk = s.recv(n - len(out))
        if not chunk:
            raise ConnectionError
        out += chunk
    return out


def main():
    conn = card()
    srv = socket.socket()
    srv.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
    srv.bind(("0.0.0.0", PORT))
    srv.listen(1)
    print(f"serving {conn.getReader()} on port {PORT}", flush=True)
    while True:
        s, addr = srv.accept()
        print("connected", addr, flush=True)
        try:
            while True:
                (n,) = struct.unpack(">I", read_exact(s, 4))
                if n == 0:
                    # A reset must never take the bridge down: fall back to a fresh connection.
                    try:
                        conn.reconnect(disposition=SCARD_RESET_CARD)
                    except Exception:
                        conn = card()
                    answer = bytes(conn.getATR())
                    print("RESET", flush=True)
                else:
                    apdu = list(read_exact(s, n))
                    data, sw1, sw2 = conn.transmit(apdu)
                    answer = bytes(data) + bytes([sw1, sw2])
                    print(f"INS {apdu[1]:02X} -> SW {sw1:02X}{sw2:02X}, {len(data)} data bytes", flush=True)
                s.sendall(struct.pack(">I", len(answer)) + answer)
        except (ConnectionError, OSError):
            print("disconnected", flush=True)
        except Exception as e:  # a card error ends this connection, not the bridge
            print("card error:", type(e).__name__, flush=True)
        finally:
            s.close()


if __name__ == "__main__":
    main()
