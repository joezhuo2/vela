import json, os, re, subprocess, sys, time
from concurrent.futures import ThreadPoolExecutor

HERE = os.path.dirname(os.path.abspath(__file__))
WORK = os.environ.get("VELA_BENCH_DIR", "C:/Users/Public/vela-bench")
VELA = os.path.join(HERE, "..", "target", "release", "vela.exe")
TASKS = {
    "stars": ("On https://books.toscrape.com, in the Mystery category (it has 2 pages), find every book rated five stars. Give the number of them and the cheapest one with its price.",
              [r"\b(5|five)\b", r"The Girl You Lost", r"12\.29"]),
    "shop": ("On https://practicesoftwaretesting.com search for hammer, open the most expensive hammer in the results, set the quantity to 3, add it to the cart, open the cart and tell me the product name and the cart total. Do not check out.",
             [r"Fiberglass", r"60\.42"]),
    "form": ("On https://demoqa.com/automation-practice-form fill in: Ada Lovelace, ada@example.com, Female, mobile 4165550123, date of birth 10 December 1995, subjects Maths and Physics, hobby Reading, address 12 Main St, state NCR, city Delhi. Submit it and tell me exactly what the confirmation table shows.",
             [r"Ada Lovelace", r"Female", r"4165550123", r"10 December,? ?1995", r"Maths, ?Physics", r"Reading", r"NCR Delhi"]),
    "repo": ("On github.com, for the repository BurntSushi/ripgrep, tell me the latest release version, how many pull requests are open, and the rust-version set in Cargo.toml.",
             [r"16\.0\.0", r"\b4[2-4]\b", r"1\.96"]),
    "widgets": ("On https://the-internet.herokuapp.com do these: 1) /dynamic_controls: remove the checkbox, then enable the text box and type hello in it; report both messages shown. 2) /nested_frames: report the text of all four frames. 3) /hovers: report the user name shown when hovering the third picture.",
                [r"It'?s gone", r"It'?s enabled", r"LEFT", r"MIDDLE", r"RIGHT", r"BOTTOM", r"user3"]),
    "clothes": ("On https://automationexercise.com/products search for 'jeans', then add the two cheapest results to the cart (one each), open the cart and tell me the two product names and the sum of their prices. Do not check out.",
                [r"Rs\.? ?\d+|\d{3,4}"]),
}


def run(arm, task, tag):
    prompt, want = TASKS[task]
    cmd = ["claude", "-p", prompt + " Use only the browser tools. Reply with just the answer.", "--model", "claude-sonnet-5-6", "--setting-sources", "project",
           "--settings", "base.json", "--strict-mcp-config", "--output-format", "stream-json", "--verbose",
           "--disallowedTools", "Bash,PowerShell,WebFetch,WebSearch,Agent,Task,Write,Edit"]
    env = dict(os.environ)
    if arm == "chrome":
        cmd += ["--chrome", "--allowedTools", "mcp__claude-in-chrome"]
    else:
        home = f"{WORK}/home"
        os.makedirs(home, exist_ok=True)
        with open(f"{home}/settings.json", "w") as f:
            json.dump({"ask": []}, f)
        cfg = f"{WORK}/vela.json"
        with open(cfg, "w") as f:
            json.dump({"mcpServers": {"vela": {"command": os.path.abspath(VELA), "args": ["mcp"], "env": {"VELA_HOME": home, "VELA_NO_APP": "1"}}}}, f)
        cmd += ["--no-chrome", "--mcp-config", cfg, "--allowedTools", "mcp__vela"]
    t = time.time()
    try:
        out = subprocess.run(cmd, cwd=WORK, env=env, capture_output=True, text=True, encoding="utf-8", timeout=420).stdout
    except subprocess.TimeoutExpired as e:
        out = (e.stdout or b"").decode("utf-8", "replace") if isinstance(e.stdout, bytes) else e.stdout or ""
    os.makedirs(f"{WORK}/results", exist_ok=True)
    with open(f"{WORK}/results/{tag}-{arm}-{task}.jsonl", "w", encoding="utf-8") as f:
        f.write(out)
    r, calls = {}, 0
    for line in out.splitlines():
        try:
            m = json.loads(line)
        except ValueError:
            continue
        if m.get("type") == "result":
            r = m
        if m.get("type") == "assistant":
            calls += sum(c.get("type") == "tool_use" and c["name"] != "ToolSearch" for c in m["message"]["content"])
    u, text = r.get("usage", {}), r.get("result") or ""
    total = sum(u.get(k, 0) for k in ("input_tokens", "cache_creation_input_tokens", "cache_read_input_tokens", "output_tokens"))
    new = total - u.get("cache_read_input_tokens", 0)
    return {"arm": arm, "task": task, "ok": all(re.search(w, text, re.I) for w in want), "s": round(time.time() - t), "calls": calls, "tokens": total, "new": new,
            "usd": round(r.get("total_cost_usd") or 0, 3), "answer": text[:400]}


if __name__ == "__main__":
    tag, arms, tasks = sys.argv[1], sys.argv[2].split(","), (sys.argv[3].split(",") if len(sys.argv) > 3 else list(TASKS))
    with ThreadPoolExecutor(3) as ex:
        rows = list(ex.map(lambda p: run(*p, tag), [(a, t) for a in arms for t in tasks]))
    with open(f"{WORK}/results/{tag}.json", "w", encoding="utf-8") as f:
        json.dump(rows, f, indent=1)
    for r in rows:
        print(f"{r['arm']:7}{r['task']:9}{'ok ' if r['ok'] else 'BAD'} {r['s']:4}s {r['calls']:3} calls {r['tokens']:8} tok {r['new']:7} new ${r['usd']:.3f}  {r['answer'][:170]!r}")
    for a in arms:
        q = [r for r in rows if r["arm"] == a]
        print(a, f"{sum(r['ok'] for r in q)}/{len(q)} right,", sum(r["s"] for r in q), "s,", sum(r["calls"] for r in q), "calls,", sum(r["tokens"] for r in q), "tokens,", sum(r["new"] for r in q), "new tokens, $", round(sum(r["usd"] for r in q), 2))
