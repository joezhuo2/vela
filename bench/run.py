import json, os, re, shutil, subprocess, sys, time
from concurrent.futures import ThreadPoolExecutor

HERE = os.path.dirname(os.path.abspath(__file__))
WORK = os.environ.get("VELA_BENCH_DIR", "C:/Users/Public/vela-bench")
VELA = os.path.join(HERE, "..", "target", "release", "vela.exe")
TASKS = {
    "stars": ("On https://books.toscrape.com, in the Mystery category (it has 2 pages), find every book rated five stars. Give the number of them and the cheapest one with its price.",
              [r"\b(5|five)\b", r"The Girl You Lost", r"12\.29"]),
    "shop": ("On https://practicesoftwaretesting.com search for hammer, open the most expensive hammer in the results, set the quantity to 3, add it to the (empty) cart, open the cart and tell me the product name and the cart total. Do not check out.",
             [r"Fiberglass", r"60\.42"]),
    "form": ("On https://demoqa.com/automation-practice-form fill in: Ada Lovelace, ada@example.com, Female, mobile 4165550123, date of birth 10 December 1995, subjects Maths and Physics, hobby Reading, address 12 Main St, state NCR, city Delhi. Submit it and tell me exactly what the confirmation table shows.",
             [r"Ada Lovelace", r"Female", r"4165550123", r"10 December,? ?1995", r"Maths, ?Physics", r"Reading", r"NCR Delhi"]),
    "repo": ("On github.com, for the repository BurntSushi/ripgrep, tell me the latest release version, how many pull requests are open, and the rust-version set in Cargo.toml.",
             [r"16\.0\.0", r"\b4[2-4]\b", r"1\.96"]),
    "widgets": ("On https://the-internet.herokuapp.com do these: 1) /dynamic_controls: remove the checkbox, then enable the text box and type hello in it; report both messages shown. 2) /nested_frames: report the text of all four frames. 3) /hovers: report the user name shown when hovering the third picture.",
                [r"It'?s gone", r"It'?s enabled", r"LEFT", r"MIDDLE", r"RIGHT", r"BOTTOM", r"user3"]),
    "clothes": ("On https://automationexercise.com/products search for 'jeans', empty the cart if it has anything in it, then add the two cheapest results to the cart (one each), open the cart and tell me the two product names and the sum of their prices. Do not check out.",
                [r"Rs\.? ?\d+|\d{3,4}"]),
    "quotes": ("On https://quotes.toscrape.com, look at every quote tagged 'love' (all pages of that tag). Which author has the second most of them, and on what date and in what place was that author born, according to the site?",
               [r"Jane Austen", r"December 16, 1775|16 December 1775", r"Steventon"]),
    "laptops": ("On https://webscraper.io/test-sites/e-commerce/more/computers/laptops, load the whole list of laptops. How many laptops are there, and what is the most expensive one with its price?",
                [r"\b117\b", r"1,?799", r"Asus ROG"]),
    "todo": ("On https://todomvc.com/examples/react/dist/ add three todos: buy milk, call Sam, pay rent. Mark 'call Sam' as done, change 'pay rent' to 'pay rent today', then show only the active ones. Tell me the items listed and the counter text.",
             [r"buy milk", r"pay rent today", r"2 items left"]),
    "paper": ("On https://arxiv.org find the paper with id 1810.04805. Tell me how many versions it has, the date and size in KB of the first and the last version, and the number of authors.",
              [r"11 Oct(ober)? 2018|October 11, 2018", r"227", r"309", r"\b(4|four)\b"]),
    "drop": ("On https://jqueryui.com/droppable/ drag the small box onto the target box in the demo. Then open the Slider demo at https://jqueryui.com/slider/ and move its handle to the far right end. Tell me the text in the target box after the drop, and whether the slider handle reached the right end.",
             [r"Dropped!", r"yes|reached|right end|100"]),
}
UNSEEN = {
    "hockey": ("On https://www.scrapethissite.com/pages/forms/ search for the team 'Boston Bruins'. How many seasons are listed for it in total, and in which year did it have the most wins, with how many wins?",
               [r"\b21\b", r"2008", r"\b53\b"]),
    "table": ("On https://datatables.net/examples/basic_init/zero_configuration.html sort the example table by salary, highest first. Tell me the first three names with their salaries.",
              [r"Angelica Ramos", r"1,200,000", r"Fiona Green", r"Paul Byrd"]),
    "alert": ("On https://www.demoblaze.com open the Laptops category, open 'MacBook air', add it to the (empty) cart, then open the cart and tell me the total. Do not place the order.",
              [r"\b700\b"]),
    "npm": ("On https://www.npmjs.com open the page of the package left-pad and tell me its version and its license as shown there.",
            [r"1\.3\.0", r"WTFPL"]),
}
TASKS |= UNSEEN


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


def table(rows):
    for r in rows:
        print(f"{r['arm']:7}{r['task']:9}{'ok ' if r['ok'] else 'BAD'} {r['s']:4}s {r['calls']:3} calls {r['tokens']:8} tok {r['new']:7} new ${r['usd']:.3f}  {r['answer'][:150]!r}")
    for part, names in (("tuned", set(TASKS) - set(UNSEEN)), ("unseen", set(UNSEEN)), ("all", set(TASKS))):
        for a in sorted({r["arm"] for r in rows}):
            q = [r for r in rows if r["arm"] == a and r["task"] in names]
            if q:
                print(f"{part:7}{a:7}{sum(r['ok'] for r in q)}/{len(q)} right {sum(r['s'] for r in q):5} s {sum(r['calls'] for r in q):4} calls {sum(r['tokens'] for r in q):9} tokens {sum(r['new'] for r in q):8} new ${sum(r['usd'] for r in q):.2f}")


if __name__ == "__main__":
    tag, arms, tasks = sys.argv[1], sys.argv[2].split(","), (sys.argv[3].split(",") if len(sys.argv) > 3 else list(TASKS))
    env = dict(os.environ, VELA_HOME=f"{WORK}/home")
    if "vela" in arms and os.path.exists(f"{WORK}/home"):
        subprocess.run([VELA, "stop"], env=env, capture_output=True)
        time.sleep(1)
        shutil.rmtree(f"{WORK}/home/profile", ignore_errors=True)
    with ThreadPoolExecutor(4) as ex:
        rows = list(ex.map(lambda p: run(*p, tag), [(a, t) for t in tasks for a in arms]))
    with open(f"{WORK}/results/{tag}.json", "w", encoding="utf-8") as f:
        json.dump(rows, f, indent=1)
    table(rows)
