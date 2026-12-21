"""Runs functions of one Python file on JSON cases from standard input, one per line.

Arguments: the source file, and the file to write answers to.
"""

import importlib
import importlib.util
import io
import json
import math
import os
import site
import sys
import sysconfig


SPECIAL_FLOATS = {
    "-0": -0.0,
    "NaN": float("nan"),
    "Infinity": float("inf"),
    "-Infinity": float("-inf"),
}


def decode(value):
    if isinstance(value, dict) and list(value.keys()) == ["$num"] and value["$num"] in SPECIAL_FLOATS:
        return SPECIAL_FLOATS[value["$num"]]
    if isinstance(value, list):
        return [decode(v) for v in value]
    return value


def snapshot(value):
    if value is None or type(value) is bool:
        return (type(value).__name__, value)
    if type(value) is int:
        return ("int", value)
    if type(value) is float:
        if math.isnan(value):
            return ("float", "NaN")
        if value == 0.0:
            return ("float", "-0.0" if math.copysign(1.0, value) < 0 else "0.0")
        return ("float", value)
    if type(value) is str:
        return ("str", value)
    if type(value) is list:
        return ("list", [snapshot(v) for v in value])
    if type(value) is tuple:
        return ("tuple", [snapshot(v) for v in value])
    if type(value) is dict:
        return ("dict", [(snapshot(k), snapshot(v)) for k, v in value.items()])
    return (type(value).__name__, repr(value))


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
        if value == 0.0 and math.copysign(1.0, value) < 0:
            return {"$num": "-0"}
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
    args = [decode(a) for a in case["args"]]
    before = snapshot(args)
    error = result = None
    sys.stdout = printed
    try:
        result = getattr(module, case["fn"])(*args)
    except (KeyboardInterrupt, SystemExit):
        raise
    except BaseException as e:
        error = e
    finally:
        sys.stdout = sys.__stdout__
    if printed.getvalue():
        return {"refused": "it prints"}
    if snapshot(args) != before:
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


def is_installed(path, source_real, outside):
    if path == source_real:
        return False
    if path.startswith(outside):
        return True
    parts = path.split(os.sep)
    return "site-packages" in parts or "dist-packages" in parts


source, out = sys.argv[1:3]
source_real = os.path.realpath(source)
# This script, and what the machine loads into every Python (Debian has one in /etc).
started = files()
sys.stdout = io.StringIO()
module = load(source)
sys.stdout = sys.__stdout__
with open(out, "w", encoding="utf-8") as file:
    for line in sys.stdin.buffer:
        # Text from JSON is fresh for every case, so no case sees what another did to its arguments.
        print(json.dumps(answer(module, json.loads(line)), allow_nan=False), file=file, flush=True)
    loaded = files() - started | {source_real}
    # Not Python's own library, and no installed package.
    paths = sysconfig.get_paths()
    installed = {os.path.realpath(paths[k]) for k in ("stdlib", "platstdlib", "purelib", "platlib")}
    try:
        installed.update(os.path.realpath(p) for p in site.getsitepackages())
    except AttributeError:
        pass
    try:
        user_site = site.getusersitepackages()
        if isinstance(user_site, str):
            installed.add(os.path.realpath(user_site))
    except AttributeError:
        pass
    outside = tuple(p + os.sep for p in installed)
    own = sorted(p for p in loaded if not is_installed(p, source_real, outside))
    print(json.dumps({"loaded": own}), file=file)
