"""Runs functions of one Python file on JSON cases from standard input, one per line.

Arguments: the source file, and the file to write answers to.
"""

import importlib
import importlib.util
import io
import json
import math
import os
import sys
import sysconfig


def encode(value):
    if value is None or isinstance(value, bool):
        return value
    if type(value) is int:
        return value if -(2**63) <= value < 2**63 else {"$int": str(value)}
    if type(value) is float:
        if math.isnan(value):
            return {"$num": "NaN"}
        if math.isinf(value):
            return {"$num": "Infinity" if value > 0 else "-Infinity"}
        return value
    if type(value) is str:
        value.encode("utf-8")  # A lone surrogate is an error here.
        return value
    if type(value) in (list, tuple):
        return [encode(v) for v in value]
    raise TypeError(f"a value of type {type(value).__name__} can't be recorded")


def load(source):
    """The module under the name that the project's own imports give it."""
    folder, file = os.path.split(source)
    names = [os.path.splitext(file)[0]]
    while os.path.isfile(os.path.join(folder, "__init__.py")):
        folder, name = os.path.split(folder)
        names.insert(0, name)
    sys.path.insert(0, folder)
    if len(names) > 1:
        importlib.import_module(".".join(names[:-1]))
    name = ".".join(names)
    spec = importlib.util.spec_from_file_location(name, source)
    module = importlib.util.module_from_spec(spec)
    sys.modules[name] = module
    spec.loader.exec_module(module)
    return module


def answer(module, case):
    printed = io.StringIO()
    args = case["args"]
    before = json.dumps(args)
    error = result = None
    sys.stdout = printed
    try:
        result = getattr(module, case["fn"])(*args)
    except KeyboardInterrupt:
        raise
    except BaseException as e:
        error = e
    finally:
        sys.stdout = sys.__stdout__
    if printed.getvalue():
        return {"refused": "it prints"}
    if json.dumps(args) != before:
        return {"refused": "it changes its arguments"}
    if error is not None:
        text = str(error).encode("utf-8", "replace").decode()
        return {"error": text, "error_type": type(error).__name__}
    try:
        return {"ok": encode(result)}
    except (TypeError, UnicodeEncodeError) as e:
        return {"refused": str(e)}


def files():
    found = (getattr(m, "__file__", None) for m in list(sys.modules.values()))
    return {os.path.realpath(path) for path in found if path and path.endswith(".py")}


source, out = sys.argv[1:3]
# This script, and what the machine loads into every Python (Debian has one in /etc).
started = files()
sys.stdout = io.StringIO()
module = load(source)
sys.stdout = sys.__stdout__
with open(out, "w", encoding="utf-8") as file:
    for line in sys.stdin.buffer:
        # Text from JSON is fresh for every case, so no case sees what another did to its arguments.
        print(json.dumps(answer(module, json.loads(line)), allow_nan=False), file=file, flush=True)
    loaded = files() - started | {os.path.realpath(source)}
    # Not Python's own library, and no installed package.
    paths = sysconfig.get_paths()
    installed = {os.path.realpath(paths[k]) for k in ("stdlib", "platstdlib", "purelib", "platlib")}
    outside = tuple(p + os.sep for p in installed)
    own = sorted(p for p in loaded if not p.startswith(outside) and "-packages" not in p)
    print(json.dumps({"loaded": own}), file=file)
