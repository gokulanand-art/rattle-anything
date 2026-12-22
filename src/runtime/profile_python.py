"""Installed as `sitecustomize` in a scratch folder for a profiled or captured Python run.

The Rust host sets these environment variables:
  RATTLE_ANYTHING_PROFILE_DIR   folder where this process writes <pid>.json
  RATTLE_ANYTHING_TARGETS       JSON list of {file, path, name, line, capture}
  RATTLE_ANYTHING_CAPTURE_LIMIT at most this many captured calls (0 captures none)

This file measures calls of the target functions and, when asked, the arguments
that they were called with. It never records their answers: the host asks the
original again, so recordings stay deterministic and fingerprinted.
"""

import atexit
import json
import math
import os
import sys
import threading
import time

_DIR = os.environ.get("RATTLE_ANYTHING_PROFILE_DIR")

if _DIR:
    try:
        _TARGETS = json.loads(os.environ.get("RATTLE_ANYTHING_TARGETS", "[]"))
    except Exception:
        _TARGETS = []
    try:
        _LIMIT = int(os.environ.get("RATTLE_ANYTHING_CAPTURE_LIMIT", "0") or 0)
    except Exception:
        _LIMIT = 0

    _BY_FILE = {}
    for _t in _TARGETS:
        _p = os.path.realpath(str(_t.get("path", "")))
        _key = (str(_t.get("name", "")), int(_t.get("line", 0)))
        _BY_FILE.setdefault(_p, {})[_key] = _t

    _LOCK = threading.Lock()
    _STATS = {}
    _CAPTURED = []
    _CAPTURE_SEEN = 0
    _ACTIVE = {}
    _REAL = {}
    _BEGUN = time.perf_counter()

    def _real(filename):
        p = _REAL.get(filename)
        if p is None:
            try:
                p = os.path.realpath(filename)
            except Exception:
                p = filename
            _REAL[filename] = p
        return p

    def _spec(code):
        return _BY_FILE.get(_real(code.co_filename), {}).get(
            (code.co_name, code.co_firstlineno)
        )

    def _encode(value):
        if value is None or isinstance(value, bool):
            return value
        if type(value) is int:
            return value if -(2**63) <= value < 2**63 else None
        if type(value) is float:
            if math.isnan(value):
                return {"$num": "NaN"}
            if math.isinf(value):
                return {"$num": "Infinity" if value > 0 else "-Infinity"}
            if value == 0.0 and math.copysign(1.0, value) < 0:
                return {"$num": "-0"}
            return value
        if type(value) is str:
            try:
                value.encode("utf-8")
                return value
            except Exception:
                return None
        if type(value) in (list, tuple):
            out = []
            for item in value:
                encoded = _encode(item)
                if encoded is None and item is not None:
                    return None
                out.append(encoded)
            return out
        return None

    def _profiler(frame, event, arg):
        global _CAPTURE_SEEN
        code = frame.f_code
        frame_key = (threading.get_ident(), id(frame))
        if event == "call":
            spec = _spec(code)
            if spec is None:
                return
            with _LOCK:
                _ACTIVE[frame_key] = (time.perf_counter(), 0.0, code, spec)
                if spec.get("capture"):
                    _CAPTURE_SEEN += 1
                    if _LIMIT and len(_CAPTURED) < _LIMIT:
                        try:
                            names = code.co_varnames[: code.co_argcount]
                            args = []
                            ok = True
                            for name in names:
                                if name not in frame.f_locals:
                                    ok = False
                                    break
                                value = frame.f_locals[name]
                                encoded = _encode(value)
                                if encoded is None and value is not None:
                                    ok = False
                                    break
                                args.append(encoded)
                            if ok:
                                _CAPTURED.append({"fn": str(spec.get("name", "")), "args": args})
                        except Exception:
                            pass
        elif event == "return":
            with _LOCK:
                started = _ACTIVE.pop(frame_key, None)
                if started is None:
                    return
                begin, child, code, spec = started
                now = time.perf_counter()
                key = (str(spec.get("file", "")), str(spec.get("name", "")), int(spec.get("line", 0)))
                st = _STATS.get(key)
                if st is None:
                    st = {"calls": 0, "self_s": 0.0, "inclusive_s": 0.0}
                    _STATS[key] = st
                st["calls"] += 1
                st["self_s"] += max(0.0, now - begin - child)
                st["inclusive_s"] += max(0.0, now - begin)
                caller = frame.f_back
                if caller is not None:
                    parent_key = (threading.get_ident(), id(caller))
                    parent = _ACTIVE.get(parent_key)
                    if parent is not None:
                        _ACTIVE[parent_key] = (
                            parent[0],
                            parent[1] + (now - begin),
                            parent[2],
                            parent[3],
                        )

    sys.setprofile(_profiler)
    # The hook is per thread. Capture threads started after this module runs too.
    threading.setprofile(_profiler)

    def _dump():
        sys.setprofile(None)
        threading.setprofile(None)
        with _LOCK:
            out = {
                "pid": os.getpid(),
                "python": sys.version.split()[0],
                "elapsed_s": time.perf_counter() - _BEGUN,
                "functions": [
                    {"file": k[0], "name": k[1], "line": k[2], **v}
                    for k, v in _STATS.items()
                ],
                "captured": list(_CAPTURED),
                "capture_seen": _CAPTURE_SEEN,
            }
        try:
            path = os.path.join(_DIR, "%d.json" % os.getpid())
            tmp = path + ".tmp"
            with open(tmp, "w", encoding="utf-8") as file:
                json.dump(out, file)
            os.replace(tmp, path)
        except Exception:
            pass

    atexit.register(_dump)
