# OpenPGP card simulator (dev only)

SmartPGP (ANSSI's Java Card OpenPGP applet) running inside jCardSim, reachable over TCP on 127.0.0.1, for testing card code without a real token.

Licences: SmartPGP is GPL-2.0-or-later, jCardSim is Apache-2.0 (plus Bouncy Castle, Kryo, ASM, Objenesis and Oracle's Java Card API stubs it needs). They are downloaded into `~/tools/cardsim/` at dev time only and are never part of the app or the repository.

## Use

```
bash dev/cardsim/setup.sh        # download (pinned, SHA-256 checked) and build, once
bash dev/cardsim/run.sh [port]   # default port 35963; Ctrl-C to stop
python dev/cardsim/smoke.py [port]
```

Pinned: jCardSim commit `caa8af2` (3.0.5-SNAPSHOT, built from source, as no 3.x jar is published), SmartPGP branch `javacard-3.0.4` commit `1e861d6` (master needs Java Card 3.1 APIs jCardSim lacks) with SmartPGP's own `support_extended_length.patch`, Java Card API 3.0.5u3 from `martinpaljak/oracle_javacard_sdks`.

Protocol, per connection, repeated: 4-byte big-endian length N, then N bytes of a command APDU; the reply is a 4-byte length plus the response (data + SW). N = 0 resets the card (its state stays, as on a real card) and the reply is the ATR. One connection at a time; card state lives as long as the process. The log shows INS and SW only, never data.

Card defaults: user PIN `123456`, admin PIN `12345678`, AID `D276000124010304AFAF000000010000`, RSA 2048 for all three keys (change with PUT DATA C1/C2/C3, e.g. P-256). Restarting the server gives a fresh card.

## Curve25519: opcard-rs on Linux (prepared, not yet run)

SmartPGP's Java Card 3.0.4 branch has no X25519 or Ed25519, so the Curve25519 path is proved against Nitrokey's
opcard-rs (Rust, LGPL-3.0; downloaded and built only in the test VM, never part of the app) running as a virtual card
through vsmartcard's `vpcd`, with `pcsc_bridge.py` giving it the same TCP framing as CardServer. Steps, in a Debian 13 or
Ubuntu 24.04 VM with a host-only or NAT network:

```
sudo apt install -y build-essential git pkg-config libpcsclite-dev pcscd vsmartcard-vpcd python3-pyscard gnupg scdaemon curl
curl https://sh.rustup.rs -sSf | sh -s -- -y && . ~/.cargo/env
git clone https://github.com/Nitrokey/opcard-rs && cd opcard-rs && git checkout v1.6.1   # or the latest tag; write it down
sudo systemctl restart pcscd                         # vpcd listens on localhost:35963 for a virtual card
cargo run --example vpicc --features vpicc,rsa4096-gen &   # the card attaches to vpcd
pcsc_scan -r                                         # shows "Virtual PCD 00 00"
python3 dev/cardsim/pcsc_bridge.py 35964 "Virtual PCD" &   # the app's framing on 0.0.0.0:35964
# keys made ON the card by GnuPG:
gpg --card-edit      # admin, key-attr: 2 (ECC) Curve 25519 for all three, generate (no backup), name "Tester Card <tester@kweb.test>"
gpg --export --armor tester@kweb.test > card25519.pub.asc
```

On Windows: forward the VM's port 35964 to the host (VirtualBox NAT rule, or the host-only address), then
`KWEB_CARD=<vm>:35964 kweb card decrypt|sign ...` against gpg-made messages, and for the app
`adb reverse tcp:35963 tcp:<forwarded port>` (or write `<host>:<port>` into `files/card_sim.txt`).

### What it took on the VM (2026-12-06)

- opcard-rs v1.11.0 builds with Rust 1.90 and the repository's own lockfile; Rust 1.100 fails. It needs `nettle-dev` and `clang`.
- A polkit rule, `/etc/polkit-1/rules.d/49-kweb-pcsc.rules`, lets the user (`dietpi`) use pcscd.
- Debian's pcscd exits when idle (`--auto-exit`), and that takes the virtual card down with it. For the test a drop-in, `/etc/systemd/system/pcscd.service.d/kweb-no-auto-exit.conf`, runs it without auto-exit. Remove the drop-in after testing; keep the polkit rule while the virtual card is needed.
- The virtual card keeps its keys in memory: after a restart, generate them again with openpgp-card-tools and export the public key again.
- `pcsc_bridge.py` survives a reset or card error (it reconnects instead of exiting).
