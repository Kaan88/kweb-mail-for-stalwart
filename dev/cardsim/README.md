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
