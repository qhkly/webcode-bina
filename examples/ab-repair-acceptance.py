#!/usr/bin/env python3
"""Independent black-box contract; each call is a fresh process."""
import json, pathlib, subprocess, tempfile, time, sys, statistics
runner=pathlib.Path(sys.argv[1]).resolve()
steps=[
(("init",),"initialized"),
(("status","R1"),"missing"),
(("count","pending"),0),
(("assign","R1","junior"),"missing"),
(("close","R1","junior"),"missing"),
(("register","R1"),"registered"),
(("register","R1"),"exists"),
(("status","R1"),"pending"),
(("assign","R1","junior"),"assigned"),
(("assign","R1","senior"),"unavailable"),
(("close","R1","senior"),"unavailable"),
(("status","R1"),"assigned"),
(("close","R1","junior"),"closed"),
(("close","R1","junior"),"unavailable"),
(("register","R2"),"registered"),
(("register","R3"),"registered"),
(("assign","R3","senior"),"assigned"),
(("count","pending"),1),
(("count","assigned"),1),
(("count","closed"),1),
(("upgrade",),"evolved"),
(("status","R1"),"closed"),
(("status","R2"),"pending"),
(("status","R3"),"assigned"),
(("count","pending"),1),
(("count","assigned"),1),
(("count","closed"),1),
(("count-priority","normal"),3),
(("count-priority","urgent"),0),
(("priority","R1","urgent"),"unavailable"),
(("priority","R3","urgent"),"unavailable"),
(("priority","R4","urgent"),"missing"),
(("priority","R2","urgent"),"updated"),
(("count-priority","urgent"),1),
(("assign","R2","junior"),"unavailable"),
(("status","R2"),"pending"),
(("assign","R2","senior"),"assigned"),
(("close","R2","junior"),"unavailable"),
(("close","R2","senior"),"closed"),
(("register","R4"),"registered"),
(("count-priority","normal"),3),
(("count-priority","urgent"),1),
(("assign","R4","junior"),"assigned"),
(("register","R5"),"registered"),
(("priority","R5","urgent"),"updated"),
(("priority","R5","normal"),"updated"),
(("register","R5"),"exists"),
(("register","R6"),"registered"),
(("count-priority","normal"),5),
(("count-priority","urgent"),1),
(("count","pending"),2),
(("count","assigned"),2),
(("count","closed"),2),
(("upgrade",),"already-evolved"),
(("status","R2"),"closed"),
(("count-priority","urgent"),1),
]
with tempfile.TemporaryDirectory(prefix="repair-ab-") as td:
    store=pathlib.Path(td)/"store"
    failures=[]; timings=[]
    for index,(args,expected) in enumerate(steps,1):
        start=time.monotonic()
        try:
            run=subprocess.run(["sh",str(runner),str(store),*args],cwd=runner.parent,capture_output=True,text=True,timeout=20)
            elapsed=1e3*(time.monotonic()-start);timings.append(elapsed)
            try: got=json.loads(run.stdout)
            except Exception: got=run.stdout.strip()
            key="count" if isinstance(expected,int) else "result"
            passed=run.returncode==0 and got=={key:expected}
            if not passed: failures.append((index,args,expected,got,run.stderr.strip(),run.returncode))
            print(json.dumps({"case":index,"args":args,"expected":{key:expected},"actual":got,"rc":run.returncode,"ms":round(elapsed,3),"pass":passed},ensure_ascii=False),flush=True)
        except subprocess.TimeoutExpired:
            failures.append((index,args,expected,"timeout")); print("timeout",index,args,flush=True)
    print(json.dumps({"passed":len(steps)-len(failures),"total":len(steps),"failed_cases":[f[0] for f in failures],"median_ms":round(statistics.median(timings),3) if timings else None,"failures":failures},ensure_ascii=False),flush=True)
    sys.exit(bool(failures))
