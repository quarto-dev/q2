"""What scripts/gen-host-lock and scripts/check-host-contract share: the
schema (filters/modules/profile_contract.lua) and its lock file."""

import hashlib
import json
import os
import subprocess
import tempfile
from pathlib import Path

SCHEMA = "filters/modules/profile_contract.lua"
LOCK = "filters/modules/profile_contract.lock"
BEGIN_PARAMS = "-- BEGIN PARAMS (scripts/gen-host-lock writes this table)\n"
END_PARAMS = "-- END PARAMS"


def normalized(path):
    """The file's bytes with LF line endings, as the hash reads them."""
    return Path(path).read_bytes().replace(b"\r\n", b"\n")


def digest(path):
    return hashlib.sha256(normalized(path)).hexdigest()


def load(root):
    """The schema, read by the Lua that the loader uses."""
    script = (f"local schema = dofile({json.dumps(str(Path(root) / SCHEMA))})\n"
              "io.write(pandoc.json.encode(schema))\n")
    with tempfile.TemporaryDirectory() as tmp:
        lua = Path(tmp) / "schema.lua"
        lua.write_text(script)
        r = subprocess.run([os.environ.get("QPR_PANDOC", "pandoc"), "lua", str(lua)],
                           capture_output=True, text=True)
    if r.returncode:
        raise RuntimeError(f"cannot load {SCHEMA}: {r.stderr}")
    return json.loads(r.stdout)
