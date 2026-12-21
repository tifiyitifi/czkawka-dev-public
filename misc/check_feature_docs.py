#!/usr/bin/env python3
"""Validate the fork's feature documents and their coverage links.

The check is deliberately mechanical: it resolves the files and test names a
register cites, rejects a duplicate rule id, and keeps the index and the tree in
agreement. It cannot decide whether a sentence describes the right behaviour; a
green run means the links are real, not that the prose is correct.
"""

from __future__ import annotations

import argparse
import os
import re
import sys
import tempfile
from collections.abc import Callable
from dataclasses import dataclass, field
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
TEMPLATE = "_template"
TIERS = {"T0", "T1", "T2", "T3"}
REQUIRED_FILES = ("README.md", "spec.md", "rules.md")
RULE_COLUMNS = (
    "id",
    "tier",
    "requirement",
    "example",
    "failure shape",
    "platform",
    "source",
    "coverage",
)
FENCE = re.compile(r"(?ms)^```.*?^```\s*$")
ID_PATTERN = re.compile(r"^[A-Z][A-Z0-9_-]*\d+$")
DECISION_PATTERN = re.compile(r"^\d{1,4}$")
SNAPSHOT_PATTERN = re.compile(r"^[A-Za-z0-9_.@-]+$")
TEST_ATTR = re.compile(r"(?m)^\s*#\[(?:[\w:]+::)?(?:test|rstest)(?:\([^\]]*\))?\s*\]")
IGNORE_ATTR = re.compile(r"#\[ignore(?:\([^\]]*\))?\]")


def _clean(cell: str) -> str:
    return cell.strip().strip("`").strip()


def _split_table(block: list[str]) -> list[list[str]]:
    rows: list[list[str]] = []
    for line in block:
        cells = [cell.strip().replace("\\|", "|") for cell in line.strip().strip("|").split("|")]
        if cells and all(re.fullmatch(r":?-{3,}:?", cell) for cell in cells if cell):
            continue
        rows.append(cells)
    return rows


def parse_tables(text: str) -> list[list[list[str]]]:
    tables: list[list[list[str]]] = []
    block: list[str] = []
    for line in text.splitlines():
        if line.lstrip().startswith("|"):
            block.append(line)
        elif block:
            tables.append(_split_table(block))
            block = []
    if block:
        tables.append(_split_table(block))
    return [table for table in tables if table]


def find_column(header: list[str], names: tuple[str, ...]) -> int:
    for index, cell in enumerate(header):
        if _clean(cell).lower() in names:
            return index
    return -1


def find_rule_header(header: list[str]) -> dict[str, int]:
    return {
        "id": find_column(header, ("id",)),
        "tier": find_column(header, ("tier",)),
        "requirement": find_column(header, ("requirement", "behaviour", "behavior")),
        "example": find_column(header, ("example", "examples")),
        "failure shape": find_column(header, ("failure shape", "failure")),
        "platform": find_column(header, ("platform", "platforms")),
        "source": find_column(header, ("source",)),
        "coverage": find_column(header, ("coverage",)),
    }


def cell(row: list[str], index: int) -> str:
    if index < 0 or index >= len(row):
        return ""
    return _clean(row[index])


@dataclass(frozen=True)
class Problem:
    where: str
    message: str

    def __str__(self) -> str:
        return f"{self.where}: {self.message}"


@dataclass
class RegisterRow:
    where: str
    values: dict[str, str]


@dataclass
class Checker:
    root: Path
    problems: list[Problem] = field(default_factory=list)
    warnings: list[str] = field(default_factory=list)
    feature_count: int = 0
    rule_count: int = 0

    @property
    def docs(self) -> Path:
        return self.root / "docs"

    @property
    def features(self) -> Path:
        return self.docs / "features"

    def fail(self, where: str, message: str) -> None:
        self.problems.append(Problem(where, message))

    def read(self, path: Path) -> str:
        return path.read_text(encoding="utf-8")

    def feature_dirs(self) -> list[Path]:
        if not self.features.is_dir():
            return []
        return sorted(
            path
            for path in self.features.iterdir()
            if path.is_dir() and path.name != TEMPLATE and not path.name.startswith(".")
        )

    def check_index(self) -> None:
        index = self.docs / "README.md"
        if not index.is_file():
            self.fail("docs", "missing docs/README.md")
            return
        text = FENCE.sub("", self.read(index))
        references = set(re.findall(r"features/([A-Za-z0-9_.-]+)/", text))
        directories = {path.name for path in self.feature_dirs()}
        for name in sorted(directories - references):
            self.fail("docs/README.md", f"feature '{name}' is not listed in the documented features section")
        for name in sorted(references - directories):
            self.fail("docs/README.md", f"index points at missing feature directory 'features/{name}/'")

    def check_required_files(self, feature: Path) -> None:
        for name in REQUIRED_FILES:
            if not (feature / name).is_file():
                self.fail(feature.name, f"missing required file '{name}'")

    def parse_register(self, feature: Path) -> list[RegisterRow]:
        register = feature / "rules.md"
        if not register.is_file():
            return []
        relative = register.relative_to(self.root).as_posix()
        tables = parse_tables(self.read(register))
        rule_tables = [table for table in tables if table and find_rule_header(table[0])["id"] >= 0]
        if not rule_tables:
            self.fail(relative, "no table with an Id column")
            return []

        rows: list[RegisterRow] = []
        seen: set[str] = set()
        for table in rule_tables:
            columns = find_rule_header(table[0])
            missing = [name for name, index in columns.items() if index < 0]
            if missing:
                self.fail(relative, f"rule table is missing column(s): {', '.join(missing)}")
                continue
            for line_number, raw in enumerate(table[1:], start=2):
                if not any(_clean(value) for value in raw):
                    continue
                values = {name: cell(raw, index) for name, index in columns.items()}
                where = f"{relative}:{line_number}"
                if not values["id"]:
                    self.fail(where, "empty rule id")
                    continue
                if not ID_PATTERN.match(values["id"]):
                    self.fail(
                        where,
                        f"rule id '{values['id']}' must be uppercase, start with a letter and end with a digit",
                    )
                if values["id"] in seen:
                    self.fail(where, f"duplicate rule id '{values['id']}' in this register")
                seen.add(values["id"])
                if values["tier"] not in TIERS:
                    self.fail(where, f"tier must be one of {', '.join(sorted(TIERS))}, got '{values['tier']}'")
                for name in ("requirement", "example", "failure shape", "platform", "source", "coverage"):
                    if not values[name]:
                        self.fail(where, f"empty '{name}' column")
                if values["coverage"]:
                    self.resolve_coverage(feature, where, values["coverage"])
                rows.append(RegisterRow(where, values))
        self.rule_count += len(rows)
        return rows

    def resolve_coverage(self, feature: Path, where: str, coverage: str) -> None:
        for raw in coverage.split(";"):
            token = raw.strip().strip("`").strip()
            if not token:
                continue
            kind, separator, value = token.partition(":")
            kind = kind.strip().upper()
            value = value.strip()
            if kind == "M" and not separator:
                continue
            if not separator:
                self.fail(where, f"coverage token '{token}' has no value")
                continue
            if kind in ("F", "P", "B"):
                self.resolve_test(where, kind, value)
            elif kind == "S":
                self.resolve_snapshot(where, value)
            elif kind == "D":
                self.resolve_decision(feature, where, value)
            elif kind == "M":
                continue
            elif kind == "-":
                if not value:
                    self.fail(where, "a '-:' token needs a reason")
            else:
                self.fail(where, f"unknown coverage token '{token}'")

    def resolve_test(self, where: str, kind: str, value: str) -> None:
        path_text, separator, name = value.partition("#")
        if not separator or not path_text or not name:
            self.fail(where, f"{kind}: token needs '<path>#<name>', got '{value}'")
            return
        path = self.root / path_text
        if not path.is_file():
            self.fail(where, f"{kind}: file '{path_text}' does not exist")
            return
        text = self.read(path)
        position = find_fn(text, name)
        if position is None:
            self.fail(where, f"{kind}: no fn '{name}' in '{path_text}'")
            return
        if kind == "F":
            prefix = text[max(0, position - 500) : position]
            boundary = max(prefix.rfind("}"), prefix.rfind(";"))
            attributes = prefix[boundary + 1 :]
            if not TEST_ATTR.search(attributes):
                self.fail(where, f"F: fn '{name}' in '{path_text}' has no test/rstest attribute")
            if IGNORE_ATTR.search(attributes):
                self.warnings.append(f"{where}: test '{name}' is #[ignore] and does not gate the rule")
        if kind == "P" and not (inside_proptest(text, position) or has_proptest_attribute(text, position)):
            self.fail(where, f"P: fn '{name}' in '{path_text}' is not inside a proptest block")
        if kind == "B" and not ("criterion" in text or "divan" in text or "benches/" in path_text.replace("\\", "/")):
            self.fail(where, f"B: '{path_text}' does not look like a benchmark")

    def resolve_snapshot(self, where: str, value: str) -> None:
        if not SNAPSHOT_PATTERN.match(value):
            self.fail(where, f"S: invalid snapshot name '{value}'")
            return
        names = self.snapshot_names()
        if value not in names:
            self.fail(where, f"S: no insta snapshot named '{value}'")

    def snapshot_names(self) -> set[str]:
        names: set[str] = set()
        for crate in ("czkawka_core", "czkawka_cli", "krokiet", "cedinia"):
            base = self.root / crate
            if not base.is_dir():
                continue
            for _directory, children, files in os.walk(base):
                children[:] = [child for child in children if child not in {"target", ".git", ".ai_tmp"}]
                for name in files:
                    if name.endswith(".snap"):
                        names.add(name[:-5])
                        names.add(name)
        return names

    def resolve_decision(self, feature: Path, where: str, value: str) -> None:
        if not DECISION_PATTERN.match(value):
            self.fail(where, f"D: invalid decision id '{value}'")
            return
        number = f"{int(value):04d}"
        decisions = feature / "decisions"
        if not decisions.is_dir():
            self.fail(where, f"D:{value}: missing decisions directory")
            return
        matches = sorted(decisions.glob(f"{number}-*.md"))
        if not matches:
            self.fail(where, f"D:{value}: missing decisions/{number}-*.md")

    def check_recurrences(self, feature: Path, rule_ids: set[str]) -> None:
        path = feature / "recurrences.md"
        if not path.is_file():
            return
        relative = path.relative_to(self.root).as_posix()
        for table in parse_tables(self.read(path)):
            header = table[0]
            held = find_column(header, ("held by",))
            if held < 0:
                continue
            for line_number, raw in enumerate(table[1:], start=2):
                if not any(_clean(value) for value in raw):
                    continue
                raw_held = raw[held] if held < len(raw) else ""
                for reference in re.findall(r"`([A-Z][A-Z0-9_-]*\d+)`", raw_held):
                    if reference not in rule_ids:
                        self.fail(f"{relative}:{line_number}", f"recurrence cites unknown rule '{reference}'")

    def check_feature(self, feature: Path) -> None:
        self.check_required_files(feature)
        rows = self.parse_register(feature)
        tiers = {row.values["tier"] for row in rows}
        if "T3" in tiers:
            if not (feature / "testing.md").is_file():
                self.fail(feature.name, "a T3 feature needs testing.md")
            decisions = feature / "decisions"
            records = list(decisions.glob("[0-9][0-9][0-9][0-9]-*.md")) if decisions.is_dir() else []
            if not records:
                self.fail(feature.name, "a T3 feature needs at least one decisions/NNNN-*.md record")
        self.check_recurrences(feature, {row.values["id"] for row in rows if row.values["id"]})

    def check(self, only: str | None = None) -> list[Problem]:
        if not self.docs.is_dir():
            self.fail("docs", "missing docs directory")
            return self.problems
        self.check_index()
        directories = self.feature_dirs()
        selected = [path for path in directories if only is None or path.name == only]
        if only is not None and not selected:
            self.fail(only, "feature directory does not exist")
        self.feature_count = len(selected)
        for feature in selected:
            self.check_feature(feature)
        return self.problems


def find_fn(text: str, name: str) -> int | None:
    pattern = re.compile(rf"(?m)^\s*(?:pub(?:\([^)]*\))?\s+)?(?:async\s+)?fn\s+{re.escape(name)}\s*\(")
    match = pattern.search(text)
    return None if match is None else match.start()


def inside_proptest(text: str, position: int) -> bool:
    """True when the function starts inside the last proptest! block before it."""
    start = text.rfind("proptest!", 0, position)
    if start < 0:
        return False
    brace = text.find("{", start, position)
    if brace < 0:
        return False
    depth = 0
    for char in text[brace:position]:
        if char == "{":
            depth += 1
        elif char == "}":
            depth -= 1
            if depth == 0:
                return False
    return depth > 0


def has_proptest_attribute(text: str, position: int) -> bool:
    prefix = text[max(0, position - 500) : position]
    boundary = max(prefix.rfind("}"), prefix.rfind(";"))
    return "#[proptest]" in prefix[boundary + 1 :]


def write(path: Path, text: str) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(text, encoding="utf-8")


def make_demo(root: Path) -> None:
    write(
        root / "docs/README.md",
        "# Docs\n\n"
        "## Documented features\n\n"
        "| Feature | Tier | Status |\n"
        "| --- | --- | --- |\n"
        "| `demo/` | T2 | in progress |\n\n"
        "See [demo](features/demo/README.md).\n",
    )
    write(root / "docs/features/demo/README.md", "# Demo\n")
    write(root / "docs/features/demo/spec.md", "# Demo requirements\n\n- THE SYSTEM SHALL stay testable.\n")
    write(
        root / "docs/features/demo/rules.md",
        "# Demo rules\n\n"
        "| Id | Tier | Requirement | Example | Failure shape | Platform | Source | Coverage |\n"
        "| --- | --- | --- | --- | --- | --- | --- | --- |\n"
        "| DM1 | T2 | WHEN a demo runs, THE SYSTEM SHALL return one value. "
        "| `1` -> `1` | returns two values | all | #1 | "
        "`F:czkawka_core/src/demo/tests.rs#a_demo_behaves`; "
        "`P:czkawka_core/src/demo/tests.rs#a_demo_property`; "
        "`S:demo_output`; "
        "`B:czkawka_core/benches/demo.rs#bench_demo`; "
        "`D:0001`; `M`; `-:not observable on the host` |\n",
    )
    write(
        root / "docs/features/demo/recurrences.md",
        "# Demo recurrences\n\n"
        "| Id | Symptom | Coupling | Held by |\n"
        "| --- | --- | --- | --- |\n"
        "| R1 | a value changed twice | cache | `DM1` |\n",
    )
    write(root / "docs/features/demo/decisions/0001-demo.md", "# 0001 - Demo\n\n- Status: accepted\n")
    write(
        root / "czkawka_core/src/demo/tests.rs",
        "#[test]\nfn a_demo_behaves() {\n    assert_eq!(1, 1);\n}\n\n"
        "proptest! {\n    #[test]\n    fn a_demo_property(x in 0u8..10) {\n        prop_assert!(x < 10);\n    }\n}\n",
    )
    write(
        root / "czkawka_core/benches/demo.rs",
        'fn bench_demo(c: &mut criterion::Criterion) {\n    c.bench_function("demo", |b| b.iter(|| 1));\n}\n',
    )
    write(root / "czkawka_core/src/demo/__snapshots__/demo_output.snap", "1\n")


def mutate_replace(path: Path, old: str, new: str) -> None:
    text = path.read_text(encoding="utf-8")
    if old not in text:
        raise AssertionError(f"self-test fixture lost {old!r}")
    path.write_text(text.replace(old, new), encoding="utf-8")


def run_self_test() -> int:
    failed = 0

    def check_case(name: str, expected: str, mutate: Callable[[Path], None]) -> None:
        nonlocal failed
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            make_demo(root)
            mutate(root)
            problems = Checker(root).check()
            text = "\n".join(str(problem) for problem in problems).lower()
            if expected.lower() not in text:
                failed += 1
                print(f"FAIL: self-test '{name}' did not report {expected!r}")
                for problem in problems:
                    print(f"  {problem}")
            else:
                print(f"self-test: {name} passed")

    with tempfile.TemporaryDirectory() as temporary:
        valid_root = Path(temporary) / "valid"
        make_demo(valid_root)
        problems = Checker(valid_root).check()
        if problems:
            failed += 1
            print("FAIL: self-test valid sample:")
            for problem in problems:
                print(f"  {problem}")
        else:
            print("self-test: valid sample passed")

    def duplicate(root: Path) -> None:
        path = root / "docs/features/demo/rules.md"
        path.write_text(
            path.read_text(encoding="utf-8")
            + "| DM1 | T2 | WHEN duplicated, THE SYSTEM SHALL fail. | `1` -> `1` | duplicate | all | #1 | `M` |\n",
            encoding="utf-8",
        )

    check_case("duplicate id", "duplicate rule id", duplicate)
    check_case(
        "bad tier",
        "tier must be",
        lambda root: mutate_replace(root / "docs/features/demo/rules.md", "| DM1 | T2 |", "| DM1 | T9 |"),
    )
    check_case(
        "missing T3 testing",
        "a T3 feature needs testing.md",
        lambda root: mutate_replace(root / "docs/features/demo/rules.md", "| DM1 | T2 |", "| DM1 | T3 |"),
    )
    check_case(
        "missing test",
        "no fn 'missing_demo'",
        lambda root: mutate_replace(root / "docs/features/demo/rules.md", "a_demo_behaves", "missing_demo"),
    )

    def property_outside_block(root: Path) -> None:
        path = root / "czkawka_core/src/demo/tests.rs"
        text = path.read_text(encoding="utf-8")
        text = text.replace("fn a_demo_property(", "fn a_demo_property_inside(")
        path.write_text("#[test]\nfn a_demo_property() {\n    assert!(true);\n}\n\n" + text, encoding="utf-8")

    check_case("property outside block", "is not inside a proptest block", property_outside_block)

    def property_after_block(root: Path) -> None:
        path = root / "czkawka_core/src/demo/tests.rs"
        text = path.read_text(encoding="utf-8")
        text = text.replace("fn a_demo_property(", "fn a_demo_property_inside(")
        path.write_text(text + "\n#[test]\nfn a_demo_property() {\n    assert!(true);\n}\n", encoding="utf-8")

    check_case("property after block", "is not inside a proptest block", property_after_block)

    check_case(
        "missing decision",
        "missing decisions/9999",
        lambda root: mutate_replace(root / "docs/features/demo/rules.md", "`D:0001`", "`D:9999`"),
    )
    check_case(
        "missing index",
        "not listed",
        lambda root: mutate_replace(root / "docs/README.md", "[demo](features/demo/README.md)", "demo"),
    )
    return 1 if failed else 0


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description="Validate docs/features registers and coverage links.")
    parser.add_argument("--self-test", action="store_true", help="run the checker against synthetic samples")
    parser.add_argument("--feature", default=None, help="check one feature directory")
    args = parser.parse_args(argv)

    try:
        if args.self_test:
            return run_self_test()
        checker = Checker(ROOT)
        problems = checker.check(args.feature)
        for warning in checker.warnings:
            print(f"warning: {warning}")
        if problems:
            for problem in problems:
                print(f"FAIL: {problem}")
            print(f"FAIL: {len(problems)} documentation problem(s)")
            return 1
        print(f"OK: {checker.feature_count} documented feature(s), {checker.rule_count} rule(s)")
        return 0
    except Exception as exc:  # noqa: BLE001 - the checker must fail loudly, not silently pass
        print(f"FAIL: documentation checker crashed: {exc}", file=sys.stderr)
        return 2


if __name__ == "__main__":
    raise SystemExit(main())
