#!/usr/bin/env python3
"""Drives macspectrum-mcp as an agent and an editor would, and checks the answers.

  Tests/scripts/agents.py mcp|dap|basic  SERVER  [PROGRAM] [--attach]

PROGRAM is Z80 source with a label called mark, or for basic (the debug adapter with a BASIC
program), a listing with a subroutine at 100: Tests/programs has both. --attach uses the app's
computer; the app has to be open.
"""
import base64, json, os, subprocess, sys, tempfile, threading, queue

attach = "--attach" in sys.argv
words = [a for a in sys.argv[1:] if not a.startswith("--")]
if len(words) < 2 or words[0] not in ("mcp", "dap", "basic"): sys.exit(__doc__)
mode, server = words[:2]
programs = os.path.join(os.path.dirname(os.path.abspath(__file__)), "../programs")
image = os.path.abspath(words[2] if len(words) > 2 else os.path.join(programs, "count.bas" if mode == "basic" else "count.asm"))
p = subprocess.Popen([server] + (["--dap"] if mode != "mcp" else []) + (["--attach"] if attach else []), stdin=subprocess.PIPE, stdout=subprocess.PIPE)
failed = 0
threading.Timer(50, lambda: (print("FAIL  took too long", flush=True), p.kill(), os._exit(1))).start()

def check(what, ok, detail=""):
    global failed
    failed += not ok
    print(("pass  " if ok else "FAIL  ") + what + (f"  ({str(detail)[:150]})" if detail != "" else ""), flush=True)

def finish():
    p.stdin.close()
    try: p.wait(5)
    except subprocess.TimeoutExpired: check("it ends", False); p.kill()
    os._exit(1 if failed else 0)

if mode == "mcp":
    n = 0
    def rpc(method, **params):
        global n
        n += 1
        p.stdin.write((json.dumps({"jsonrpc": "2.0", "id": n, "method": method, "params": params}) + "\n").encode()); p.stdin.flush()
        return json.loads(p.stdout.readline())["result"]
    def tool(name, **a):
        r = rpc("tools/call", name=name, arguments=a)
        text = "\n".join(c.get("text", "") for c in r["content"])
        return r.get("isError", False), text, [c for c in r["content"] if c["type"] == "image"]
    rpc("initialize", protocolVersion="2025-06-18", capabilities={}, clientInfo={"name": "test", "version": "1"})
    check("lists tools", len(rpc("tools/list")["tools"]) > 60)
    err, t, _ = tool("models"); check("lists the models", all(f'"{m}"' in t for m in "zx80 zx81 ts1000 16k 48k plus 128k plus2 plus2a plus3 ql".split()))
    err, t, _ = tool("machines"); check("lists the machines", not err and '"id"' in t, t[:80])
    check("a machine by its id", not tool("status", machine=json.loads(t)[0]["id"])[0])
    err, t, _ = tool("set_machine", model="48k"); check("changes model", not err and '"48k"' in t, t[:80])
    err, t, _ = tool("options_fitted"); check("lists the add-ons", not err and '"id"' in t)
    err, t, _ = tool("set_real_time", on=False); check("holds it still", not err, t)
    err, t, _ = tool("open", path=image); check("opens a program", not err, t.split("\n")[0])
    err, t, _ = tool("run", seconds=4); check("runs", not err, t.split("\n")[0])
    err, t, im = tool("screenshot"); check("takes a screenshot", not err and im and base64.b64decode(im[0]["data"])[:4] == b"\x89PNG", t)
    err, t, _ = tool("press_keys", keys=["space"], seconds=0.2, after=0.5); check("presses a key", not err, t.split("\n")[0])
    err, t, _ = tool("registers"); check("registers", not err and "sp=$" in t)
    err, t, _ = tool("keep"); check("keeps a snapshot", not err)
    err, t, _ = tool("measure_cycles", start="mark", end="mark", repeat=3); check("times a loop", not err and "average" in t, t)
    err, t, _ = tool("add_breakpoint", kind="interrupt"); check("adds a breakpoint", not err, t.split("\n")[0])
    err, t, _ = tool("run", seconds=1); check("stops there", "Interrupted" in t, t.split("\n")[0])
    err, t, _ = tool("step_back"); check("steps back", not err, t.split("\n")[0])
    err, t, _ = tool("delete_breakpoint", all=True); check("deletes it", not err)
    err, t, _ = tool("restore"); check("restores", not err)
    err, a, _ = tool("status"); tool("run", seconds=0.5); tool("restore"); err, b, _ = tool("status"); check("nothing moves between calls", a == b)
    err, t, _ = tool("write_memory", address="$A000", text="HELLO"); err2, t, _ = tool("read_memory", address="$A000", length=8)
    check("writes and reads memory", not err and not err2 and "48 45 4C 4C 4F" in t, t[:60])
    err, t, _ = tool("evaluate", expression="nonsense("); check("mistakes are errors", err, t)
    err, t, _ = tool("find_symbols", text="mar"); check("finds symbols", "mark" in t, t[:80])
    err, t, _ = tool("hardware"); check("the hardware", not err and t.startswith("{"))
    err, t, _ = tool("regions"); check("the memory", not err and "$" in t)
    path = os.path.join(tempfile.mkdtemp(), "test.sna")
    err, t, _ = tool("save_snapshot", path=path); check("saves a snapshot", not err and os.path.getsize(path) == 49179, t)
    err, t, _ = tool("set_listing", text="10 LET a=1\n20 LET a=a+1: GO TO 20", restart=True, run=True); check("writes BASIC", not err, t)
    err, t, _ = tool("basic_set_breakpoint", line=20, condition="a > 5"); check("a breakpoint in BASIC", not err, t)
    err, t, _ = tool("run", seconds=10); err2, t2, _ = tool("basic_evaluate", expression="a"); check("stops when it's true", "Reached line 20" in t and t2 == "6", (t.split("\n")[0], t2))
    err, t, _ = tool("basic_step", kind="into"); check("steps BASIC", not err and "At line 20" in t, t)
    tool("delete_breakpoint", all=True)
    err, t, _ = tool("set_real_time", on=True); check("lets it go", not err, t)
    if attach: err, t, _ = tool("continue"); check("goes on in the window", not err, t.split("\n")[0])
    finish()

events, replies = queue.Queue(), queue.Queue()
sys.excepthook = lambda k, e, t: (print(f"FAIL  line {t.tb_lineno}: {k.__name__} {e}", flush=True), p.kill(), os._exit(1))
def reader():
    while True:
        length = 0
        while True:
            l = p.stdout.readline()
            if not l: return
            if l == b"\r\n": break
            if l.lower().startswith(b"content-length:"): length = int(l.split(b":")[1])
        m = json.loads(p.stdout.read(length))
        (events if m["type"] == "event" else replies).put(m)
threading.Thread(target=reader, daemon=True).start()
seq = 0
def ask(command, **a):
    global seq
    seq += 1
    b = json.dumps({"seq": seq, "type": "request", "command": command, "arguments": a}).encode()
    p.stdin.write(b"Content-Length: %d\r\n\r\n" % len(b) + b); p.stdin.flush()
    r = replies.get(timeout=8)
    if not r["success"]: check(command, False, r.get("message"))
    return r.get("body", {})
def event(name, timeout=8):
    while True:
        e = events.get(timeout=timeout)
        if e["event"] == name: return e.get("body", {})
def top():
    f = ask("stackTrace", threadId=1)["stackFrames"][0]
    return f["name"], f.get("source", {}).get("name"), f["line"], f.get("instructionPointerReference")

check("initialises", ask("initialize", adapterID="macspectrum").get("supportsStepBack"))
event("initialized")
if mode == "basic":
    ask("launch", program=image, stopOnEntry=True, model="48k")
    ask("setExceptionBreakpoints", filters=["errors"])
    lines = open(image).read().split("\n")
    at = 1 + next(i for i, l in enumerate(lines) if l.startswith("110"))
    b = ask("setBreakpoints", source={"path": image}, breakpoints=[{"line": at, "condition": "score = 3"}])["breakpoints"][0]; check("a breakpoint on a line", b["verified"], b)
    ask("configurationDone")
    check("stops on entry", event("stopped", 25)["reason"] == "entry" and top()[2] == 1, top())
    ask("continue", threadId=1); s = event("stopped"); check("stops at it", s["reason"] == "breakpoint" and top()[2] == at, (s, top()))
    check("a variable", ask("evaluate", expression="score*2")["result"] == "6")
    check("variables", any(v["name"].startswith("score") for v in ask("variables", variablesReference=3)["variables"]))
    ask("stepOut", threadId=1); event("stopped"); check("steps out", lines[top()[2] - 1].startswith("30"), top())
    ask("next", threadId=1); event("stopped"); ask("next", threadId=1); event("stopped"); check("steps", top()[2] > 0, top())
    ask("setBreakpoints", source={"path": image}, breakpoints=[])
    ask("continue", threadId=1); s = event("stopped", 15); check("stops at an error", s["reason"] == "exception" and lines[top()[2] - 1].startswith("50"), s)
    check("says which", ask("exceptionInfo", threadId=1)["description"] != "")
    ask("disconnect")
    finish()
ask("launch", program=image, stopOnEntry=True)
ask("setExceptionBreakpoints", filters=[])
b = ask("setFunctionBreakpoints", breakpoints=[{"name": "mark"}])["breakpoints"][0]; check("a breakpoint on a label", b["verified"], b)
ask("configurationDone")
check("stops on entry", event("stopped")["reason"] == "entry", top())
ask("continue", threadId=1)
s = event("stopped"); t = top(); check("stops at it", s["reason"] == "breakpoint" and t[0].startswith("mark"), t)
check("knows the source line", t[1] is not None and t[2] > 0, t)
ask("setFunctionBreakpoints", breakpoints=[])
before = top()
ask("next", threadId=1); event("stopped"); t = top(); check("next goes to another line", t[2] != before[2], (before, t))
if t[1]:
    src = ask("stackTrace", threadId=1)["stackFrames"][0]["source"]["path"]
    r = ask("setBreakpoints", source={"path": src}, breakpoints=[{"line": t[2]}])["breakpoints"][0]; check("a breakpoint on a line", r["verified"], r)
ask("stepIn", threadId=1, granularity="instruction"); event("stopped"); x = top()
ask("stepBack", threadId=1); event("stopped"); check("steps back", top()[3] == t[3], (x[3], top()[3]))
v = ask("variables", variablesReference=1)["variables"]; check("registers", len(v) == 8 and v[0]["name"] == "pc", len(v))
check("evaluates", ask("evaluate", expression="sp + 4")["result"].startswith("$"))
d = ask("disassemble", memoryReference=t[3], instructionCount=8)["instructions"]; check("disassembles", len(d) == 8, d[0]["instruction"])
m = ask("readMemory", memoryReference=t[3], count=16); check("reads memory", len(base64.b64decode(m["data"])) == 16)
ask("setBreakpoints", source={"path": "x"}, breakpoints=[])
ask("continue", threadId=1)
import time; time.sleep(1)
ask("pause", threadId=1); check("pauses", event("stopped")["reason"] in ("pause", "breakpoint"))
ask("disconnect")
finish()
