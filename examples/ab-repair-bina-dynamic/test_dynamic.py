"""Independent arbitrary short-text identity checks beyond the six fixed IDs."""
from pathlib import Path
import json
import subprocess
import tempfile

HERE = Path(__file__).resolve().parent

with tempfile.TemporaryDirectory() as tmp:
    db = str(Path(tmp) / "store")
    n = 0

    def expect(*args, want):
        global n
        result = json.loads(subprocess.check_output(["sh", str(HERE / "run.sh"), db, *args], text=True))
        assert result == want, (args, result, want)
        n += 1

    expect("init", want={"result": "initialized"})
    ids = ["Job-9472", "job-9472", "维修-32", "space key"] + [f"job-{x:05}" for x in range(16)]
    for ident in ids:
        expect("register", ident, want={"result": "registered"})
        expect("register", ident, want={"result": "exists"})
    for ident in ids[:5]:
        expect("assign", ident, "senior", want={"result": "assigned"})
    expect("upgrade", want={"result": "evolved"})
    expect("count-priority", "normal", want={"count": 20})
    for ident in ids[:5]:
        expect("close", ident, "senior", want={"result": "closed"})
    for ident in ids[5:]:
        expect("priority", ident, "urgent", want={"result": "updated"})
    expect("count-priority", "urgent", want={"count": 15})
    expect("count", "closed", want={"count": 5})
    expect("register", "新工单", want={"result": "registered"})
    expect("count-priority", "normal", want={"count": 6})
    print(f"{n} arbitrary-ID checks passed")
