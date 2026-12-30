# Benchmark

`bench/run.py` gives the same tasks to Claude Code twice: once with Vela, once with Claude in Chrome. The model, prompt and all other tools are the same, and both run at the same time, four tasks at once.

```
python bench/run.py mytag vela,chrome
python bench/run.py mytag vela stars,form
```

It needs a release build, Claude Code, and Chrome open with the Claude extension. It costs about $2 for all 15 tasks.

## Results, December 29, 2026

Claude Sonnet 5.6, one run per task. Seconds and thousands of tokens:

| Task | Vela s | Chrome s | Vela tokens | Chrome tokens |
|---|---|---|---|---|
| stars: five-star books over two pages | 10 | 12 | 76 | 137 |
| shop: search, quantity, cart total | 27 | 44 | 135 | 326 |
| form: long form with date and pickers | 15 | 40 | 71 | 276 |
| repo: three facts on GitHub | 13 | 22 | 107 | 180 |
| widgets: async controls, frames, hover | 19 | 52 | 126 | 314 |
| clothes: two cheapest into the cart | 13 | 46 | 90 | 287 |
| quotes: count over pages, then look up | 9 | 13 | 93 | 127 |
| laptops: press Load more to the end | 17 | 32 | 77 | 242 |
| todo: add, edit, filter | 13 | 18 | 127 | 181 |
| paper: facts on arXiv | 4 | 9 | 53 | 135 |
| drop: drag, then a slider, in frames | 14 | 23 | 139 | 230 |
| hockey: search a table | 6 | 11 | 53 | 126 |
| table: sort by salary | 8 | 16 | 76 | 205 |
| alert: shop with a JavaScript alert | 24 | 40 | 92 | 274 |
| npm: package page | 22 | 34 | 93 | 276 |

| | Vela | Chrome |
|---|---|---|
| Tuned on (11) | 154 s, 1.09 M, $0.37 | 311 s, 2.44 M, $1.11 |
| Never seen before (4) | 60 s, 0.31 M, $0.17 | 101 s, 0.88 M, $0.37 |

## Limits

- One run per task, so single rows are rough. The totals point clearly one way.
- Both got every task right. These tasks do not show that Vela is more accurate, only that it is as accurate with less.
- `table` and `npm` were first marked wrong for both because the expected answers in the script were outdated. The script was fixed, and both passed when run again.
- Approvals were off for Vela, because nobody was there to answer.
- None of the tasks used a login or a site that fights bots. Those are below.

## Sites with bot protection

20 sites known for bot protection, each opened once with a new Chrome profile on a home connection, December 29, 2026. Plain Chrome, also with a new profile and no agent, opened the same list the same evening.

| | Vela | Plain Chrome |
|---|---|---|
| Opened with real content | 19 of 20 | 19 of 20 |
| Asked for a person | Reddit | Reddit |

The others were Stack Overflow, Indeed, Glassdoor, Udemy, Tripadvisor, Etsy, Nike, Home Depot, Best Buy, Walmart, Zillow, StockX, Canada Goose, Amazon, Ticketmaster, Google, Kayak, G2 and Crunchbase. Some showed a check that cleared by itself.

So Vela is not blocked more than normal Chrome, and it does not get past more either. Claude in Chrome and headless browsers were not tried on this list.

This is opening one page, not a long task. Sites change their checks, and many quick visits can bring one up.

## Sign-in pages

GitHub, Google, LinkedIn, Amazon, Microsoft, X, Discord and Notion: all eight sign-in pages were read and recognised. Nobody signed in. Whole logins were only tested on a local site: wrong password, second step, handing over, staying signed in after a restart and after Chrome was killed.
