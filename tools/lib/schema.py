"""tools/lib/schema.py: a small JSON Schema checker (the subset the port's schema files use), Python
3.9+, standard library only (helper port).

Keywords: type (a name or a list), const, enum, properties, required, additionalProperties
(false or a schema), patternProperties, items, minItems, maxItems, uniqueItems, minLength,
pattern, minimum, maximum, oneOf, anyOf, $ref ("#/$defs/<name>" only), $defs. Anything else
in a schema is an error, so a typo cannot pass silently.
"""
import re

KNOWN = {"$schema", "$id", "$comment", "title", "description", "type", "const", "enum", "properties", "required",
         "additionalProperties", "patternProperties", "items", "minItems", "maxItems", "uniqueItems",
         "minLength", "pattern", "minimum", "maximum", "oneOf", "anyOf", "$ref", "$defs", "examples"}
TYPES = {"string": str, "integer": int, "number": (int, float), "boolean": bool, "null": type(None),
         "object": dict, "array": list}


def _type_ok(v, t):
    if t in ("integer", "number") and isinstance(v, bool):
        return False
    if t == "integer" and isinstance(v, float):
        return v.is_integer()
    return isinstance(v, TYPES[t])


def validate(value, schema, root=None, path="$"):
    """[error strings] for value against schema (empty when it conforms)."""
    root = root if root is not None else schema
    errs = []
    unknown = set(schema) - KNOWN
    if unknown:
        return ["{}: schema uses unsupported keywords {}".format(path, sorted(unknown))]
    if "$ref" in schema:
        ref = schema["$ref"]
        m = re.fullmatch(r"#/\$defs/([A-Za-z0-9_-]+)", ref)
        if not m or m.group(1) not in root.get("$defs", {}):
            return ["{}: unresolved $ref {}".format(path, ref)]
        errs += validate(value, root["$defs"][m.group(1)], root, path)
    if "type" in schema:
        ts = schema["type"] if isinstance(schema["type"], list) else [schema["type"]]
        if not any(_type_ok(value, t) for t in ts):
            return errs + ["{}: {} is not {}".format(path, type(value).__name__, "/".join(ts))]
    if "const" in schema and value != schema["const"]:
        errs.append("{}: {!r} is not {!r}".format(path, value, schema["const"]))
    if "enum" in schema and value not in schema["enum"]:
        errs.append("{}: {!r} not in {}".format(path, value, schema["enum"]))
    if isinstance(value, str):
        if "minLength" in schema and len(value) < schema["minLength"]:
            errs.append("{}: shorter than {}".format(path, schema["minLength"]))
        if "pattern" in schema and not re.search(schema["pattern"], value):
            errs.append("{}: {!r} does not match {}".format(path, value[:60], schema["pattern"]))
    if isinstance(value, (int, float)) and not isinstance(value, bool):
        if "minimum" in schema and value < schema["minimum"]:
            errs.append("{}: {} < {}".format(path, value, schema["minimum"]))
        if "maximum" in schema and value > schema["maximum"]:
            errs.append("{}: {} > {}".format(path, value, schema["maximum"]))
    if isinstance(value, dict):
        props = schema.get("properties", {})
        for k in schema.get("required", []):
            if k not in value:
                errs.append("{}: lacks {}".format(path, k))
        pats = [(re.compile(p), s) for p, s in schema.get("patternProperties", {}).items()]
        for k, v in value.items():
            sub = "{}.{}".format(path, k)
            matched = False
            if k in props:
                errs += validate(v, props[k], root, sub)
                matched = True
            for rx, s in pats:
                if rx.search(k):
                    errs += validate(v, s, root, sub)
                    matched = True
            if not matched:
                ap = schema.get("additionalProperties", True)
                if ap is False:
                    errs.append("{}: unexpected member".format(sub))
                elif isinstance(ap, dict):
                    errs += validate(v, ap, root, sub)
    if isinstance(value, list):
        if "minItems" in schema and len(value) < schema["minItems"]:
            errs.append("{}: fewer than {} items".format(path, schema["minItems"]))
        if "maxItems" in schema and len(value) > schema["maxItems"]:
            errs.append("{}: more than {} items".format(path, schema["maxItems"]))
        if schema.get("uniqueItems"):
            seen = []
            for v in value:
                if v in seen:
                    errs.append("{}: duplicate item {!r}".format(path, v))
                seen.append(v)
        if "items" in schema:
            for i, v in enumerate(value):
                errs += validate(v, schema["items"], root, "{}[{}]".format(path, i))
    for key in ("oneOf", "anyOf"):
        if key in schema:
            ok = [s for s in schema[key] if not validate(value, s, root, path)]
            if key == "oneOf" and len(ok) != 1:
                errs.append("{}: matches {} of the oneOf branches, want 1".format(path, len(ok)))
            if key == "anyOf" and not ok:
                errs.append("{}: matches none of the anyOf branches".format(path))
    return errs
