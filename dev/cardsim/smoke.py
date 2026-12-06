"""Smoke test for the card simulator: python dev/cardsim/smoke.py [port]"""
import socket
import struct
import sys

port = int(sys.argv[1]) if len(sys.argv) > 1 else 35963
s = socket.create_connection(("127.0.0.1", port))


def recv_exact(n):
    buf = b""
    while len(buf) < n:
        chunk = s.recv(n - len(buf))
        if not chunk:
            raise EOFError
        buf += chunk
    return buf


def frame(data):
    s.sendall(struct.pack(">I", len(data)) + data)
    (n,) = struct.unpack(">I", recv_exact(4))
    return recv_exact(n)


def apdu(name, hexcmd, expect=None):
    r = frame(bytes.fromhex(hexcmd))
    sw, data = r[-2:].hex().upper(), r[:-2]
    ok = "" if expect is None else (" OK" if sw == expect else " UNEXPECTED")
    print(f"{name:28} SW {sw} ({len(data)} data bytes){ok}")
    return sw, data


def get_all(name, hexcmd):
    """Follow 61xx with GET RESPONSE; returns the full data."""
    sw, data = apdu(name, hexcmd)
    while sw.startswith("61"):
        sw, more = apdu("  GET RESPONSE", "00C00000" + sw[2:])
        data += more
    return sw, data


print("ATR", frame(b"").hex().upper())
apdu("SELECT", "00A4040006D27600012401", "9000")
sw, d = apdu("GET DATA 6E", "00CA006E00", "9000")
print("  6E:", d.hex().upper())
apdu("VERIFY PW1 (82)", "002000820631323334 3536".replace(" ", ""), "9000")
apdu("VERIFY PW3", "00200083083132333435363738", "9000")

# RSA 2048 (default attributes): short Le, the key comes in 61xx pieces
sw, d = get_all("GENERATE RSA2048 (short Le)", "0047800002B60000")
print(f"  total {len(d)} bytes, final SW {sw}")
# Same with extended Le
sw, d = apdu("GENERATE RSA2048 (ext Le)", "00478000" + "000002B800" + "0000")
print(f"  total {len(d)} bytes")

# switch the decryption key (B8, attribute C2) to ECDH P-256: 12 2A8648CE3D030107
apdu("PUT DATA C2 = ECDH P-256", "00DA00C2" + "09" + "122A8648CE3D030107", "9000")
sw, d = get_all("GENERATE ECC P-256 (B8)", "0047800002B80000")
print(f"  total {len(d)} bytes, final SW {sw}")

# reset: state kept, PIN state cleared
print("ATR after reset", frame(b"").hex().upper())
apdu("SELECT", "00A4040006D27600012401", "9000")
apdu("READ PUBKEY B8 (no PIN)", "0047810002B80000", "9000")
apdu("PSO:CDS without PIN", "002A9E9A0401020304", "6982")

# command chaining: PSO:CDS with a SHA-256 DigestInfo (51 bytes) in two pieces, RSA 2048 key B6
apdu("VERIFY PW1 (81)", "00200081063132333435 36".replace(" ", ""), "9000")
di = bytes.fromhex("3031300D060960864801650304020105000420") + bytes(32)
apdu("PSO:CDS chained part 1", "102A9E9A" + "%02X" % 20 + di[:20].hex(), "9000")
sw, d = get_all("PSO:CDS chained part 2", "002A9E9A" + "%02X" % (len(di) - 20) + di[20:].hex() + "00")
print(f"  signature {len(d)} bytes, final SW {sw}")
# extended Lc: 250-byte private DO 0101 (write needs PW1 in mode 82)
apdu("VERIFY PW1 (82)", "00200082063132333435 36".replace(" ", ""), "9000")
apdu("PUT DATA 0101 (ext Lc 250)", "00DA0101" + "0000FA" + "AB" * 250, "9000")
sw, d = apdu("GET DATA 0101", "00CA010100", "9000")
print(f"  read back {len(d)} bytes, equal: {d == bytes([0xAB]) * 250}")
s.close()
