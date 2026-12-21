"""Prints the top-level functions of a Python file as JSON. Reads its text only, and never runs it."""

import ast
import json
import sys

SCALARS = {"int": "int", "float": "float", "bool": "bool", "str": "string", "None": "unit"}
LISTS = {"list", "List", "typing.List"}
# Calls whose answer or effect a port can't repeat.
EFFECTS = {
    "print": "prints",
    "input": "reads standard input",
    "open": "opens files",
    "exec": "runs code from text",
    "eval": "runs code from text",
}
MODULES = {
    "time": "reads the clock",
    "datetime": "may read the clock",
    "random": "draws random numbers",
    "secrets": "draws random numbers",
    "uuid": "draws random numbers",
    "os": "uses the operating system",
    "subprocess": "starts programs",
    "socket": "uses the network",
    "requests": "uses the network",
    "urllib": "uses the network",
    "sys": "uses the interpreter's state",
}


class Refused(Exception):
    pass


def type_of(node, what):
    if node is None:
        raise Refused(f"{what} has no type annotation")
    if isinstance(node, ast.Constant) and isinstance(node.value, str):
        node = ast.parse(node.value, mode="eval").body
    text = ast.unparse(node)
    if text in SCALARS:
        return SCALARS[text]
    if isinstance(node, ast.Subscript) and ast.unparse(node.value) in LISTS:
        inner = type_of(node.slice, what)
        if inner == "unit" or inner.startswith("list<"):
            raise Refused(f"{what} has type `{text}`; only flat lists of scalars can cross")
        return f"list<{inner}>"
    raise Refused(f"{what} has type `{text}`, which can't cross")


def signature(f):
    if isinstance(f, ast.AsyncFunctionDef):
        raise Refused("it is async")
    if f.decorator_list:
        raise Refused("it has a decorator, which may change what it does")
    a = f.args
    if a.vararg or a.kwarg:
        raise Refused("it takes any number of arguments")
    if a.kwonlyargs:
        raise Refused("it has keyword-only parameters")
    if a.defaults:
        raise Refused("it has default values; a port takes every argument")
    params = []
    for p in a.posonlyargs + a.args:
        t = type_of(p.annotation, f"parameter `{p.arg}`")
        if t == "unit":
            raise Refused(f"parameter `{p.arg}` is always None")
        params.append({"name": p.arg, "type": t})
    return {"params": params, "returns": type_of(f.returns, "the return value")}


def local_names(f):
    names = {p.arg for p in f.args.posonlyargs + f.args.args + f.args.kwonlyargs}
    if f.args.vararg:
        names.add(f.args.vararg.arg)
    if f.args.kwarg:
        names.add(f.args.kwarg.arg)
    for node in ast.walk(f):
        if isinstance(node, ast.Name) and isinstance(node.ctx, ast.Store):
            names.add(node.id)
    return names


def describe(f, imported):
    out = {"name": f.name, "line": f.lineno, "lines": f.end_lineno - f.lineno + 1}
    effects, ints, strings, loops = [], [], [], False
    shadowed = local_names(f)
    docstring = f.body[0].value if ast.get_docstring(f, clean=False) is not None else None
    negated = set()
    for node in ast.walk(f):
        if (
            isinstance(node, ast.UnaryOp)
            and isinstance(node.op, ast.USub)
            and isinstance(node.operand, ast.Constant)
            and type(node.operand.value) is int
        ):
            negated.add(node.operand)
            val = -node.operand.value
            if -(2**63) <= val < 2**63:
                ints.append(val)
    for node in ast.walk(f):
        if isinstance(node, (ast.Yield, ast.YieldFrom)):
            out["refused"] = "it is a generator"
        elif isinstance(node, (ast.Global, ast.Nonlocal)):
            effects.append("changes variables outside it")
        elif isinstance(node, (ast.For, ast.While, ast.comprehension)):
            loops = True
        elif isinstance(node, ast.Call) and isinstance(node.func, ast.Name):
            if node.func.id in EFFECTS:
                effects.append(EFFECTS[node.func.id])
            elif node.func.id == f.name:
                loops = True
        elif isinstance(node, ast.Constant) and node is not docstring and node not in negated:
            if type(node.value) is int and -(2**63) <= node.value < 2**63:
                ints.append(node.value)
            elif type(node.value) is str and node.value.isprintable():
                strings.append(node.value)
        if isinstance(node, ast.Name) and node.id in imported and node.id not in shadowed:
            effects.append(MODULES[imported[node.id]])
    if "refused" not in out:
        try:
            out["signature"] = signature(f)
        except Refused as e:
            out["refused"] = str(e)
        except SyntaxError:
            out["refused"] = "a type annotation is no Python"
    out.update(effects=list(dict.fromkeys(effects)), ints=ints, strings=strings, loops=loops)
    return out


tree = ast.parse(sys.stdin.buffer.read())
imported = {}
for node in ast.walk(tree):
    if isinstance(node, ast.Import):
        for name in node.names:
            top = name.name.split(".")[0]
            if top in MODULES:
                imported[name.asname or top] = top
    elif isinstance(node, ast.ImportFrom) and node.level == 0:
        top = (node.module or "").split(".")[0]
        if top in MODULES:
            for name in node.names:
                imported[name.asname or name.name] = top
found = {}
for f in tree.body:
    if isinstance(f, (ast.FunctionDef, ast.AsyncFunctionDef)) and not f.name.startswith("_"):
        # The last definition of a name is the one that callers get.
        found[f.name] = describe(f, imported)
json.dump(list(found.values()), sys.stdout)
