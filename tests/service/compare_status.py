"""Says what differs between two answers of /api/v1/status taken on one machine at one moment:
one by the sandboxed service and one by the same agent outside it.

Usage: python3 -I compare_status.py inside.json outside.json
Numbers that move by themselves are not compared, but whether they are there at all is.
"""

import json
import sys

Value = None | bool | int | float | str | list["Value"] | dict[str, "Value"]

# The key that tells the entries of a list apart.
LISTS = {
    "disks": "mount",
    "network": "name",
    "temperatures": "name",
    "processes": "pid",
    "plugins": "id",
    "items": "id",
    "cores": "index",
    "problems": "subject",
}
# Lists that are a moment's selection: only the entries both hold are compared.
SELECTIONS = {"processes"}
# Numbers that do not move in the seconds between the two answers.
FIXED = {"total_bytes", "swap_total_bytes", "index", "pid"}


def kind(value: Value) -> str:
    if isinstance(value, bool):
        return "bool"
    return "number" if isinstance(value, (int, float)) else type(value).__name__


def differences(inside: Value, outside: Value, path: str, name: str) -> list[str]:
    if kind(inside) != kind(outside):
        return [f"{path}: {inside!r} inside, {outside!r} outside"]
    if isinstance(inside, dict):
        return of_objects(inside, outside, path)
    if isinstance(inside, list):
        return of_lists(inside, outside, path, name)
    fixed = kind(inside) != "number" or name in FIXED
    return [f"{path}: {inside!r} inside, {outside!r} outside"] if fixed and inside != outside else []


def of_objects(inside: dict, outside: dict, path: str) -> list[str]:
    found = [f"{path}.{key}: only on one side" for key in set(inside) ^ set(outside)]
    for key in sorted(set(inside) & set(outside)):
        found += differences(inside[key], outside[key], f"{path}.{key}", key)
    return found


def of_lists(inside: list, outside: list, path: str, name: str) -> list[str]:
    key = LISTS.get(name)
    if key is None:
        same = sorted(map(json.dumps, inside)) == sorted(map(json.dumps, outside))
        return [] if same else [f"{path}: {inside!r} inside, {outside!r} outside"]
    ours = {entry[key]: entry for entry in inside}
    theirs = {entry[key]: entry for entry in outside}
    found = [] if len(ours) == len(theirs) else [f"{path}: {len(ours)} inside, {len(theirs)} outside"]
    if name not in SELECTIONS:
        found += [f"{path}[{lone}]: only on one side" for lone in set(ours) ^ set(theirs)]
    for common in sorted(set(ours) & set(theirs), key=str):
        found += differences(ours[common], theirs[common], f"{path}[{common}]", name)
    return found


def compare(inside: Value, outside: Value) -> list[str]:
    # The time of the answer, not a figure of the machine.
    for answer in (inside, outside):
        answer["time"]["unix_s"] = 0
    return differences(inside, outside, "status", "status")


def main(paths: list[str]) -> int:
    answers = []
    for path in paths:
        with open(path, encoding="utf-8") as file:
            answers.append(json.load(file))
    found = compare(*answers)
    print("\n".join(found) if found else "same figures")
    return 1 if found else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
