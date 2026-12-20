#!/usr/bin/env python3
"""Stands in for a language model, so that a real MCP client can be tested without an account or a network.

  scripted-model.py PORT CODE SEEN

It speaks the streaming form of OpenAI's chat completions. A client that offers it the tool `execute`, as
OpenCode does for MCP tools, is told once to run the JavaScript in the file CODE. What came back goes to the
file SEEN. It decides nothing: which tools are called is written in CODE.
"""

import http.server
import json
import pathlib
import sys

port, code, seen = int(sys.argv[1]), pathlib.Path(sys.argv[2]).read_text(), pathlib.Path(sys.argv[3])


class Model(http.server.BaseHTTPRequestHandler):
    def log_message(self, *_):
        pass

    def do_POST(self):
        request = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        offered = [t["function"]["name"] for t in request.get("tools", [])]
        answers = [m for m in request["messages"] if m["role"] == "tool"]
        if answers:
            seen.write_text(json.dumps(answers[-1]["content"]))
            delta, reason = {"role": "assistant", "content": "done"}, "stop"
        elif "execute" in offered:
            call = {"name": "execute", "arguments": json.dumps({"code": code})}
            delta = {"role": "assistant", "tool_calls": [{"index": 0, "id": "call_1", "type": "function", "function": call}]}
            reason = "tool_calls"
        else:
            # The client asks for a title of the conversation, too.
            delta, reason = {"role": "assistant", "content": "test"}, "stop"
        self.send_response(200)
        self.send_header("Content-Type", "text/event-stream")
        self.end_headers()
        for part, end in ((delta, None), ({}, reason)):
            choice = {"index": 0, "delta": part, "finish_reason": end}
            chunk = {"id": "1", "object": "chat.completion.chunk", "created": 0, "model": "scripted", "choices": [choice]}
            self.wfile.write(f"data: {json.dumps(chunk)}\n\n".encode())
        self.wfile.write(b"data: [DONE]\n\n")


http.server.ThreadingHTTPServer(("127.0.0.1", port), Model).serve_forever()
