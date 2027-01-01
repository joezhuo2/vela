import base64, json, os, re, shutil, subprocess, sys, threading, time, uuid
from collections import Counter
from concurrent.futures import ThreadPoolExecutor
from http.server import SimpleHTTPRequestHandler, ThreadingHTTPServer

HERE = os.path.dirname(os.path.abspath(__file__))
WORK = os.environ.get("VELA_BENCH_DIR", "C:/Users/Public/vela-bench")
VELA = os.environ.get("VELA_EXE", os.path.join(HERE, "..", "target", "release", "vela.exe"))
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

SITE = os.path.join(HERE, "site")
HARD = {
    "map": ("map.html", "The map is a drawing. Find the pin named 'Harbor Cafe', click it, and tell me its phone number.",
            {"place": "Harbor Cafe"}, [r"555-0142"]),
    "stock": ("stock.html", "In the stock list tick exactly SKU-0042 and SKU-3417, save the selection, and tell me how many of each are in stock.",
              {"sel": ["SKU-0042", "SKU-3417"]}, [rf"\b{41 * 7919 % 983}\b", rf"\b{3416 * 7919 % 983}\b"]),
    "board": ("board.html", "On the board drag 'Fix login' from To do to Done, between 'Ship v2' and 'Write docs'. Then drag 'Update logo' to the top of In progress. Leave the rest as it is and tell me the cards in Done from top to bottom.",
              {"To do": ["Call supplier", "Fix login page text", "Plan offsite"], "In progress": ["Update logo", "Tax report", "New icons"], "Done": ["Ship v2", "Fix login", "Write docs", "Hire tester"]},
              [r"Ship v2[\s\S]*Fix login[\s\S]*Write docs[\s\S]*Hire tester"]),
    "letter": ("letter.html", "In the letter, turn the first line into a heading with the Heading button, make only the word 'urgent' bold, and add a new last paragraph 'Thanks, Ada'. Change nothing else. Save it and tell me what the page says.",
               {"h": ["Order update"], "bold": ["urgent"], "all": ["Order update", "Your order is urgent and ships on Friday. Please keep the invoice.", "Write to us with any question.", "Thanks, Ada"]}, [r"saved"]),
    "stay": ("stay.html", "Reserve a room from 28 February 2028 to 3 March 2028 for 2 guests and tell me the code.",
             {"from": "2028-02-28", "to": "2028-03-03", "guests": 2}, [r"\b291\b"]),
    "panes": ("panes.html", "What is the code of the last note in the Archive panel, after all of its notes have loaded? Then accept the terms at the bottom.",
              {"ok": True}, [r"AR-620"]),
    "ship": ("ship.html", "In the Billing form, which is inside the Delivery frame, enter postal code K1A 0B1, choose Express, turn insurance on and save. Touch no other form. Tell me the number you get.",
             {"zip": "K1A 0B1", "speed": "Express", "ins": True}, [r"BL-787"]),
    "ticker": ("ticker.html", "Press Watch for ACME and for Zeta, and for nothing else. Tell me what the page says you are watching.",
               {"watch": ["ACME", "Zeta"]}, [r"ACME", r"Zeta"]),
    "knobs": ("knobs.html", "Set Brightness to exactly 73 and Contrast to exactly -20, leave Warmth alone, and press Apply. Tell me the three values.",
              {"b": 73, "k": -20, "w": 30}, [r"73", r"[-\u2212\u2013]\s?20", r"30"]),
}
PRIYA = max(k for k in range(84) if (k * 5 + k // 7) % 7 == 1)
HELD = {
    "seats": ("seats.html", "The seat map is a drawing with rows A to H and seats 1 to 12. Choose seats E9 and E10, confirm, and tell me the total.",
              {"sel": ["E10", "E9"]}, [r"\b110\b"]),
    "grid": ("grid.html", "In the sales grid click the cell of Region 412 in the column Q4 2028 and tell me the number of its note.",
             {"r": 412, "q": "Q4 2028"}, [r"\b965\b"]),
    "teams": ("teams.html", "Drag Kim to Team B, between Lee and Noor, and drag Ravi to the end of Team A. Save the teams and tell me who is in Team B, in order.",
              {"A": ["Ana", "Kimura", "Omar", "Ravi"], "B": ["Lee", "Kim", "Noor"], "C": ["Sol"]}, [r"Lee[\s\S]*Kim[\s\S]*Noor"]),
    "notes": ("notes.html", "In the meeting notes change Monday to Tuesday and turn the last three lines into a bullet list. Change nothing else. Save and tell me what the page says.",
              {"ul": ["laptop", "charger", "badge"], "ol": [], "all": ["Team meeting on Tuesday", "Bring these things:", "laptop", "charger", "badge"]}, [r"saved"]),
    "alarm": ("alarm.html", "Set an alarm for 9 November 2031 at 06:45 and tell me what the page says.",
              {"Day": "09", "Month": "Nov", "Year": "2031", "Hour": "06", "Minute": "45"}, [r"09? Nov\w* 2031"]),
    "mail": ("mail.html", "Open the oldest message from Priya Nair (not Priya Shah) and tell me the reference at the very end of it.",
             {"open": PRIYA}, [rf"RF-{(PRIYA * 613 + 77) % 9001}\b"]),
    "club": ("club.html", "Link the club card with member number 4821 7730 1945, valid until 11/29, branch Leith, and tell me the receipt.",
             {"a": "4821 7730 1945", "b": "11 / 29", "c": "Leith"}, [r"CC-19455"]),
    "lots": ("lots.html", "In the auction bid 180 on 'Brass lamp' (not the pair) and 240 on 'Silk rug', one bid each. Tell me what the page says about your bids.",
             {"bids": [["Brass lamp", "180"], ["Silk rug", "240"]]}, [r"180", r"240"]),
}
LOCAL = HARD | HELD
SETS = {"web": list(TASKS), "web-unseen": list(UNSEEN), "hard": list(HARD), "held": list(HELD)}
TASKS |= UNSEEN
EVENTS, PORT = {}, 0


class Site(SimpleHTTPRequestHandler):
    def translate_path(self, path):
        return os.path.join(SITE, os.path.basename(path.split("?")[0]))

    def do_POST(self):
        body = self.rfile.read(int(self.headers.get("Content-Length", 0)))
        EVENTS.setdefault(self.path.split("/")[1], []).append(json.loads(body))
        self.send_response(204)
        self.end_headers()

    def end_headers(self):
        self.send_header("Cache-Control", "no-store")
        super().end_headers()

    def log_message(self, *a):
        pass


def transcript(out):
    r, calls, failed, again, last, pics = {}, 0, 0, 0, None, []
    for line in out.splitlines():
        try:
            m = json.loads(line)
        except ValueError:
            continue
        if m.get("type") == "result":
            r = m
        msg = m.get("message")
        content = msg.get("content") if isinstance(msg, dict) else None
        for c in content if isinstance(content, list) else []:
            if c.get("type") == "tool_use" and c["name"] != "ToolSearch":
                calls += 1
                key = json.dumps([c["name"], c["input"]], sort_keys=True)
                again += key == last
                last = key
            if c.get("type") == "tool_result":
                failed += bool(c.get("is_error"))
                pics += [x["source"]["data"] for x in c["content"] if isinstance(x, dict) and x.get("type") == "image" and "data" in x.get("source", {})] if isinstance(c.get("content"), list) else []
    return r, calls, failed, again, pics


def cause(row, state_ok, answer_ok):
    if row["cut"]:
        return "ran out of time"
    if not row["answer"]:
        return "no answer"
    if state_ok is False:
        if row["wrong"]:
            return "used the wrong thing"
        if row["values"]:
            return "wrong value on the page"
        return "did not finish on the page"
    return "" if answer_ok else "page right, answer wrong"


def shot(key, path):
    logs = f"{WORK}/home/logs"
    for f in sorted(os.listdir(logs) if os.path.isdir(logs) else [], key=lambda f: -os.path.getmtime(f"{logs}/{f}")):
        with open(f"{logs}/{f}", encoding="utf-8") as h:
            if key in h.read():
                subprocess.run([VELA, "-s", f[:-6], "look", "--shot", path], env=dict(os.environ, VELA_HOME=f"{WORK}/home", VELA_NO_APP="1"), capture_output=True, timeout=60)
                return


def run(arm, task, n, tag):
    key = uuid.uuid4().hex[:8]
    goal = None
    if task in LOCAL:
        page, prompt, goal, want = LOCAL[task]
        prompt = f"On http://127.0.0.1:{PORT}/{key}/{page} do this: {prompt}"
    else:
        prompt, want = TASKS[task]
    cmd = ["claude", "-p", prompt + " Use only the browser tools. Reply with just the answer.", "--model", "claude-sonnet-5-6", "--setting-sources", "project",
           "--settings", "base.json", "--strict-mcp-config", "--output-format", "stream-json", "--verbose",
           "--disallowedTools", "Bash,PowerShell,WebFetch,WebSearch,Agent,Task,Write,Edit"]
    if arm == "chrome":
        cmd += ["--chrome", "--allowedTools", "mcp__claude-in-chrome"]
    else:
        cmd += ["--no-chrome", "--mcp-config", f"{WORK}/vela.json", "--allowedTools", "mcp__vela"]
    t, cut = time.time(), False
    try:
        out = subprocess.run(cmd, cwd=WORK, capture_output=True, text=True, encoding="utf-8", timeout=420).stdout
    except subprocess.TimeoutExpired as e:
        cut = True
        out = (e.stdout or b"").decode("utf-8", "replace") if isinstance(e.stdout, bytes) else e.stdout or ""
    s = round(time.time() - t)
    r, calls, failed, again, pics = transcript(out)
    u, text, ev = r.get("usage", {}), r.get("result") or "", EVENTS.pop(key, [])
    total = sum(u.get(k, 0) for k in ("input_tokens", "cache_creation_input_tokens", "cache_read_input_tokens", "output_tokens"))
    states = [e["state"] for e in ev if e["kind"] in ("state", "submit")]
    fits = lambda st: all(st.get(k) == v for k, v in goal.items())
    state_ok = bool(states and fits(states[-1])) if goal else None
    answer_ok = all(re.search(w, text, re.I) for w in want)
    count = Counter(e["kind"] for e in ev)
    row = {"arm": arm, "task": task, "n": n, "ok": state_ok is not False and answer_ok, "s": s, "cut": cut, "calls": calls, "tokens": total, "new": total - u.get("cache_read_input_tokens", 0),
           "usd": round(r.get("total_cost_usd") or 0, 3), "wrong": count["wrong"], "dead": count["dead"], "scroll": count["scroll"],
           "values": sum(e["kind"] == "submit" and not fits(e["state"]) for e in ev) if goal else 0, "failed": failed, "again": again, "answer": text[:400]}
    row["cause"] = "" if row["ok"] else cause(row, state_ok, answer_ok)
    base = f"{WORK}/results/{tag}"
    os.makedirs(base, exist_ok=True)
    with open(f"{base}/{arm}-{task}-{n}.jsonl", "w", encoding="utf-8") as f:
        f.write(out)
    if not row["ok"]:
        d = f"{base}/failed/{arm}-{task}-{n}"
        os.makedirs(d, exist_ok=True)
        pages = {e["page"]: e["text"] for e in ev if e["kind"] == "text"}
        with open(f"{d}/page.txt", "w", encoding="utf-8") as f:
            f.write("\n\n".join(f"== {k}\n{v}" for k, v in pages.items()))
        with open(f"{d}/steps.json", "w", encoding="utf-8") as f:
            json.dump({"row": row, "events": [e for e in ev if e["kind"] != "text"]}, f, indent=1)
        if pics:
            with open(f"{d}/last-seen.jpg", "wb") as f:
                f.write(base64.b64decode(pics[-1]))
        if arm == "vela":
            shot(key if goal else re.search(r"[\w.-]+\.\w+", prompt)[0], f"{d}/page.jpg")
    print(f"{arm:7}{task:9}{n} {'ok ' if row['ok'] else 'BAD'} {s:4}s {calls:3} calls {total:8} tok ${row['usd']:.3f} {row['cause']} {text[:110]!r}", flush=True)
    return row


def spread(k, n):
    z, p = 1.96, k / n
    mid, half = (p + z * z / (2 * n)) / (1 + z * z / n), z * ((p * (1 - p) + z * z / (4 * n)) / n) ** .5 / (1 + z * z / n)
    return f"{100 * p:.0f}% ({100 * max(0, mid - half):.0f} to {100 * min(1, mid + half):.0f})"


def table(rows):
    arms = sorted({r["arm"] for r in rows}, reverse=True)
    for t in dict.fromkeys(r["task"] for r in rows):
        print(f"{t:9}", "  ".join(f"{a} {sum(r['ok'] for r in q)}/{len(q)} {sum(r['s'] for r in q) / len(q):4.0f}s {sum(r['tokens'] for r in q) // len(q) // 1000:4}k" for a in arms if (q := [r for r in rows if r["arm"] == a and r["task"] == t])))
    for part, names in SETS.items():
        for a in arms:
            q = [r for r in rows if r["arm"] == a and r["task"] in names]
            if q:
                add = lambda k: sum(r[k] for r in q)
                print(f"\n{part} {a}: right {add('ok')}/{len(q)}, {spread(add('ok'), len(q))}; {add('s')} s, {add('calls')} calls, {add('tokens') / 1e6:.2f} M tokens, ${add('usd'):.2f}")
                print(f"  wrong target {add('wrong')}, no effect {add('dead')}, wrong scroll area {add('scroll')}, wrong values sent {add('values')}, failed calls {add('failed')}, repeated calls {add('again')}")
                print("  causes:", dict(Counter(r["cause"] for r in q if r["cause"])) or "none")


if __name__ == "__main__":
    tag, arms = sys.argv[1], sys.argv[2].split(",")
    tasks = [t for x in (sys.argv[3] if len(sys.argv) > 3 else "web,web-unseen,hard,held").split(",") for t in SETS.get(x, [x])]
    runs = int(sys.argv[4]) if len(sys.argv) > 4 else 5
    server = ThreadingHTTPServer(("127.0.0.1", 0), Site)
    PORT = server.server_port
    threading.Thread(target=server.serve_forever, daemon=True).start()
    home = f"{WORK}/home"
    os.makedirs(home, exist_ok=True)
    if "vela" in arms:
        subprocess.run([VELA, "stop"], env=dict(os.environ, VELA_HOME=home), capture_output=True)
        time.sleep(1)
        shutil.rmtree(f"{home}/profile", ignore_errors=True)
        shutil.rmtree(f"{home}/logs", ignore_errors=True)
    for path, body in ((f"{home}/settings.json", {"version": 2, "ask": []}), (f"{WORK}/base.json", {}),
                       (f"{WORK}/vela.json", {"mcpServers": {"vela": {"command": os.path.abspath(VELA), "args": ["mcp"], "env": {"VELA_HOME": home, "VELA_NO_APP": "1"}}}})):
        with open(path, "w") as f:
            json.dump(body, f)
    with ThreadPoolExecutor(int(os.environ.get("VELA_BENCH_JOBS", 4))) as ex:
        rows = list(ex.map(lambda p: run(*p, tag), [(a, t, n) for n in range(1, runs + 1) for t in tasks for a in arms]))
    os.makedirs(f"{WORK}/results", exist_ok=True)
    with open(f"{WORK}/results/{tag}.json", "w", encoding="utf-8") as f:
        json.dump(rows, f, indent=1)
    table(rows)
