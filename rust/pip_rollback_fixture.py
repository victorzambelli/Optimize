"""Process-only pip rollback rehearsal. No cache files or persistent settings."""
import os, subprocess, sys, tempfile
from pathlib import Path

KEY = "PIP_CACHE_DIR"

def restore(env, expected, previous):
    if env.get(KEY) != expected:
        return False
    if previous is None:
        env.pop(KEY, None)
    else:
        env[KEY] = previous
    return True

def location(env):
    p = subprocess.run([sys.executable, "-B", "-m", "pip", "cache", "dir"],
                       env=env, capture_output=True, text=True, timeout=15)
    if p.returncode or not p.stdout.strip():
        raise RuntimeError("pip cache dir unavailable")
    return Path(p.stdout.strip())

def check(ok):
    if not ok:
        raise RuntimeError("rollback mismatch")

with tempfile.TemporaryDirectory(prefix="opt-pip-") as root:
    base = Path(root)
    env = {k:v for k,v in os.environ.items() if not k.upper().startswith("PIP_")}
    env.update(PIP_CONFIG_FILE=os.devnull, PIP_NO_INDEX="1",
               PIP_DISABLE_PIP_VERSION_CHECK="1", LOCALAPPDATA=root)
    dest = str(base / "new cache")
    other = str(base / "other")
    for prior in (None, str(base / "old cache")):
        if prior is not None:
            env[KEY] = prior
        before = location(env)
        if prior is not None: check(before == Path(prior))
        env[KEY] = dest
        check(location(env) == Path(dest))
        check(restore(env, dest, prior) and env.get(KEY) == prior)
        check(location(env) == before)
        print("OK restore", "absent" if prior is None else "defined")
    env[KEY] = other
    check(not restore(env, dest, prior) and location(env) == Path(other))
    print("OK simulated conflicting edit preserved")
    del env[KEY]
    check(not restore(env, dest, prior) and KEY not in env)
    check(not Path(dest).exists())
    print("OK simulated removal preserved, no destination created")

