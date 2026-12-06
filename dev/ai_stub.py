#!/usr/bin/env python3
"""A scripted stand-in for an OpenAI-compatible service, to try the assistant on the emulator
without a real model. Test tool only: no model, no network beyond the port it listens on.

    python3 dev/ai_stub.py [--port 18090] [--script dev/ai_stub_script.json]

On the emulator: `adb reverse tcp:18090 tcp:18090`, then in the assistant's settings choose
"Other address" with http://127.0.0.1:18090/v1, any key, the model `stub`.

The script is a JSON list of rules, tried in order against the user's last message:

    [{"when": "free", "calls": [{"name": "find_free_time", "arguments": {"from": "2026-12-07"}}]},
     {"when": "hello", "text": "Hello from the stub."}]

A rule with `calls` asks for those tools; the next request (with their results) is answered
with the first lines of each result, so what the tool gave can be seen on the screen. A rule
with `text` answers that. No rule matches: the stub says so. `{today}` in an argument becomes
today's date. A rule may have `then`: calls made after the first ones, with `{first_id}` the first
`id=` their results named (`{first_recurrence}` the first `recurrence=`); a `read_message` whose result names a next offset is called again
with it until the mail was read to its end. The script is read again on every request, so it can be changed while it runs.
"""

import argparse
import datetime
import json
import os
import re
import sys
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

SCRIPT = os.path.join(os.path.dirname(os.path.abspath(__file__)), "ai_stub_script.json")
RESULT_LINES = 12


def load(path):
    try:
        with open(path, encoding="utf-8") as f:
            return json.load(f)
    except (OSError, ValueError) as e:
        print(f"script not read: {e}", file=sys.stderr)
        return []


def text_of(content):
    if isinstance(content, str):
        return content
    if isinstance(content, list):
        return "".join(p.get("text", "") for p in content if isinstance(p, dict))
    return ""


def fill(value, extra=None):
    """The value with {today} and the names in `extra` replaced, inside strings only."""
    names = {"{today}": datetime.date.today().isoformat(), **(extra or {})}
    if isinstance(value, str):
        for name, text in names.items():
            value = value.replace(name, text)
        return value
    if isinstance(value, dict):
        return {k: fill(v, extra) for k, v in value.items()}
    if isinstance(value, list):
        return [fill(v, extra) for v in value]
    return value


def answer(messages, script):
    """(text, calls) for this request."""
    last = messages[-1] if messages else {}
    # A rule with `then`: after its first calls, the same calls again with {first_id} (the first
    # `id=` of the results) and {next_offset} (the offset a cut read_message names) filled in.
    if last.get("role") == "tool" and str(last.get("tool_call_id", "")).startswith("call_"):
        parts = last["tool_call_id"].split("_")
        n = int(parts[1]) if len(parts) > 1 and parts[1].isdigit() else -1
        rule = script[n] if 0 <= n < len(script) else {}
        if rule.get("then"):
            # Only the results of this round: the tool messages after the last assistant message.
            recent = []
            for m in reversed(messages):
                if m.get("role") != "tool":
                    break
                recent.insert(0, text_of(m.get("content")))
            results = "\n".join(recent)
            # An entry's own line starts with its id (a calendar's line says "calendar id=").
            first = re.search(r"(?m)^id=(\S+)", results) or re.search(r"id=(\S+)", results)
            recurrence = re.search(r"recurrence=(\S+)", results)
            names = {
                "{first_id}": first.group(1) if first else "",
                "{first_recurrence}": recurrence.group(1) if recurrence else "",
            }
            calls = [
                {"id": f"then_{i}", "name": c["name"], "arguments": json.dumps(fill(c.get("arguments", {}), names))}
                for i, c in enumerate(rule["then"])
            ]
            return "", calls
    if last.get("role") == "tool" and str(last.get("tool_call_id", "")).startswith("then_"):
        rule_text = text_of(last.get("content"))
        more = re.search(r"offset=(\d+)", rule_text)
        prior = next((m for m in reversed(messages) if m.get("role") == "assistant"), {})
        asked = (prior.get("tool_calls") or [{}])[0].get("function", {})
        if more and asked.get("name") == "read_message" and len(messages) < 40:
            args = json.loads(asked.get("arguments") or "{}")
            args["offset"] = int(more.group(1))
            return "", [{"id": f"then_{len(messages)}", "name": "read_message", "arguments": json.dumps(args)}]
    if last.get("role") == "tool":
        results = []
        for m in reversed(messages):
            if m.get("role") != "tool":
                break
            lines = text_of(m.get("content")).splitlines()
            # Leave out the frame line of the result.
            shown = [l for l in lines if not l.startswith("<tool_result") and l != "</tool_result>"]
            if len(shown) > RESULT_LINES:
                shown = shown[: RESULT_LINES // 2] + ["..."] + shown[-RESULT_LINES // 2 :]
            results.insert(0, "\n".join(shown))
        return "The stub read:\n\n" + "\n\n".join(results), []
    user = ""
    for m in reversed(messages):
        if m.get("role") == "user":
            user = text_of(m.get("content"))
            break
    # The user's own words are the last <text> block of the message.
    said = user.rsplit("<text>", 1)[-1].split("</text>", 1)[0].lower()
    for n, rule in enumerate(script):
        if rule.get("when", "").lower() in said:
            if rule.get("calls"):
                calls = [
                    {"id": f"call_{n}_{i}", "name": c["name"], "arguments": json.dumps(fill(c.get("arguments", {})))}
                    for i, c in enumerate(rule["calls"])
                ]
                return rule.get("text", ""), calls
            return fill(rule.get("text", "")), []
    return "The stub has no rule for that.", []


class Stub(BaseHTTPRequestHandler):
    script_path = SCRIPT

    def log_message(self, fmt, *args):
        sys.stderr.write("stub: " + (fmt % args) + "\n")

    def send_json(self, status, body):
        data = json.dumps(body).encode()
        self.send_response(status)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)

    def do_GET(self):
        if self.path.rstrip("/").endswith("/models"):
            self.send_json(200, {"object": "list", "data": [{"id": "stub", "object": "model"}]})
        else:
            self.send_json(404, {"error": {"message": "not found"}})

    def do_POST(self):
        if not self.path.rstrip("/").endswith("/chat/completions"):
            self.send_json(404, {"error": {"message": "not found"}})
            return
        length = int(self.headers.get("Content-Length", "0"))
        body = json.loads(self.rfile.read(length) or b"{}")
        messages = body.get("messages", [])
        size = sum(len(text_of(m.get("content"))) for m in messages)
        sys.stderr.write(f"stub: request of {size} characters, {len(body.get('tools', []))} tools\n")
        text, calls = answer(messages, load(self.script_path))
        if body.get("stream"):
            self.stream(text, calls)
        else:
            message = {"role": "assistant", "content": text or None}
            if calls:
                message["tool_calls"] = [
                    {"id": c["id"], "type": "function", "function": {"name": c["name"], "arguments": c["arguments"]}}
                    for c in calls
                ]
            reason = "tool_calls" if calls else "stop"
            self.send_json(200, {"choices": [{"index": 0, "message": message, "finish_reason": reason}]})

    def stream(self, text, calls):
        self.send_response(200)
        self.send_header("Content-Type", "text/event-stream")
        self.end_headers()

        def event(delta, reason=None):
            payload = {"choices": [{"index": 0, "delta": delta, "finish_reason": reason}]}
            self.wfile.write(f"data: {json.dumps(payload)}\n\n".encode())
            self.wfile.flush()

        event({"role": "assistant"})
        if text:
            event({"content": text})
        for i, c in enumerate(calls):
            event({"tool_calls": [{"index": i, "id": c["id"], "type": "function",
                                   "function": {"name": c["name"], "arguments": c["arguments"]}}]})
        event({}, "tool_calls" if calls else "stop")
        self.wfile.write(b"data: [DONE]\n\n")
        self.wfile.flush()


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--port", type=int, default=18090)
    parser.add_argument("--script", default=SCRIPT)
    args = parser.parse_args()
    Stub.script_path = args.script
    # A port another stub holds must fail here, not be shared (Windows lets both listen).
    ThreadingHTTPServer.allow_reuse_address = False
    server = ThreadingHTTPServer(("127.0.0.1", args.port), Stub)
    print(f"stub listening on http://127.0.0.1:{args.port}/v1 with {args.script}", file=sys.stderr)
    server.serve_forever()


if __name__ == "__main__":
    main()
