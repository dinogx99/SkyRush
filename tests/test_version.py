"""One version for a release: every copy matches pyproject.toml. A copy that
lags makes a release that reports the wrong version."""

from __future__ import annotations

import re
import tomllib
from pathlib import Path


import skyrush

ROOT = Path(__file__).resolve().parents[1]
VERSION = tomllib.loads((ROOT / "pyproject.toml").read_text(encoding="utf-8"))["project"]["version"]


def test_the_version_is_a_release_version():
    assert re.fullmatch(r"\d+\.\d+\.\d+", VERSION), VERSION


def test_the_package_reports_it():
    assert skyrush.__version__ == VERSION


def test_the_client_crates_and_their_lock_entries_carry_it():
    cargo = tomllib.loads((ROOT / "clients" / "Cargo.toml").read_text(encoding="utf-8"))
    assert cargo["workspace"]["package"]["version"] == VERSION
    lock = tomllib.loads((ROOT / "clients" / "Cargo.lock").read_text(encoding="utf-8"))
    ours = {p["name"]: p["version"] for p in lock["package"] if p["name"].startswith("skyrush-") and "source" not in p}
    assert ours, "no workspace crates in Cargo.lock"
    assert {name: VERSION for name in ours} == ours
