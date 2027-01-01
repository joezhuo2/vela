# Benchmark

`bench/run.py` gives the same tasks to Claude Code twice: once with Vela, once with Claude in Chrome. The model, prompt and all other tools are the same, and both run at the same time, four tasks at once.

```
python bench/run.py mytag vela,chrome
python bench/run.py mytag vela hard 2
python bench/run.py mytag vela,chrome stars,form 5
```

It needs a release build, Claude Code, and Chrome open with the Claude extension. The last part picks tasks or a set, and the runs per task (5 if left out).

| Set | Tasks | Used to tune Vela |
|---|---|---|
| `held` | 8 hard pages in `bench/site` | Never. Run once, after the last change |
| `hard` | 9 hard pages in `bench/site` | Yes |
| `web-unseen` | 4 public sites | No, but run before, in December 2026 |
| `web` | 11 public sites | Yes |

The pages in `bench/site` check themselves: a run counts only if the page ends in the right state and the answer is right. They also count wrong steps.

## Results, January 1, 2027

Claude Sonnet 5.6, five runs per task and browser, 320 runs in all. The range is the 95% interval for the success rate.

| | Vela right | Chrome right | Vela s per run | Chrome s per run |
|---|---|---|---|---|
| Never tuned on, hard (8 tasks) | **40 of 40** (91 to 100%) | **33 of 40** (68 to 91%) | 28 | 61 |
| Tuned on, hard (9) | 45 of 45 (92 to 100%) | 45 of 45 (92 to 100%) | 17 | 66 |
| Public sites, not tuned on (4) | 20 of 20 (84 to 100%) | 20 of 20 (84 to 100%) | 14 | 30 |
| Public sites, tuned on (11) | 55 of 55 (93 to 100%) | 55 of 55 (93 to 100%) | 19 | 47 |

All 160 runs each: Vela 19.1 M tokens and $7.43, Chrome 47.0 M tokens and $19.95.

> [!IMPORTANT]
> Vela was more accurate only on the tasks it was never tuned on, and most of
> that lead comes from one page, `lots`. On the other 24 tasks both were always
> right, and Vela was faster and used fewer tokens.

### Why Claude in Chrome failed

| Runs | Task | What happened |
|---|---|---|
| 4 | `lots` | The list moved between the picture and the click: bids on the wrong lot, or without an amount |
| 2 | `notes` | The page was right, but the answer left out that it said "Saved" |
| 1 | `mail` | The answer was right, but it opened another message afterwards |

The last three can be argued about. If they count as right, Chrome has 36 of 40.

### Steps that went wrong

| | Vela, never tuned on | Chrome, never tuned on | Vela, tuned on | Chrome, tuned on |
|---|---|---|---|---|
| Clicks on the wrong thing | 0 | 4 | 2 | 0 |
| Clicks with no effect | 29 | 6 | 10 | 19 |
| Wrong values sent | 2 | 0 | 0 | 0 |
| Steps that returned an error | 48 | 21 | 5 | 28 |
| Same step repeated | 0 | 3 | 0 | 2 |

Vela made more failed steps than Chrome on the unseen pages, but recovered from all of them. Only the hard pages count wrong steps.

## Never tuned on

Seconds and thousands of tokens are means per run:

| Task | Vela right | Chrome right | Vela s | Chrome s | Vela tokens | Chrome tokens |
|---|---|---|---|---|---|---|
| seats: pick two seats on a drawn map | 5 of 5 | 5 of 5 | 13 | 23 | 108 | 217 |
| grid: one cell in a grid that scrolls both ways | 5 of 5 | 5 of 5 | 20 | 63 | 148 | 307 |
| teams: drag people between lists | 5 of 5 | 5 of 5 | 25 | 51 | 167 | 321 |
| notes: edit a note and make a bullet list | 5 of 5 | 3 of 5 | 30 | 27 | 180 | 214 |
| alarm: wheels for date and time | 5 of 5 | 5 of 5 | 71 | 73 | 356 | 506 |
| mail: the oldest message in a long list inside a panel | 5 of 5 | 4 of 5 | 30 | 113 | 178 | 729 |
| club: a form two frames deep that formats while you type | 5 of 5 | 5 of 5 | 12 | 32 | 76 | 274 |
| lots: bid in an auction that redraws and moves | 5 of 5 | 1 of 5 | 24 | 105 | 197 | 717 |

## Tuned on

| Task | Vela right | Chrome right | Vela s | Chrome s | Vela tokens | Chrome tokens |
|---|---|---|---|---|---|---|
| map: find a pin on a drawn map | 5 of 5 | 5 of 5 | 18 | 47 | 125 | 247 |
| stock: two rows of a very long list | 5 of 5 | 5 of 5 | 22 | 98 | 173 | 383 |
| board: drag cards between columns | 5 of 5 | 5 of 5 | 20 | 50 | 132 | 205 |
| letter: format a letter | 5 of 5 | 5 of 5 | 19 | 86 | 128 | 280 |
| stay: date range in a custom picker | 5 of 5 | 5 of 5 | 22 | 71 | 145 | 376 |
| panes: load a list to its end inside a panel | 5 of 5 | 5 of 5 | 18 | 104 | 99 | 502 |
| ship: a form three frames deep | 5 of 5 | 5 of 5 | 11 | 57 | 71 | 345 |
| ticker: two rows of a table that reorders itself | 5 of 5 | 5 of 5 | 11 | 39 | 71 | 291 |
| knobs: sliders to exact values | 5 of 5 | 5 of 5 | 15 | 44 | 114 | 259 |

## Public sites

| Task | Vela right | Chrome right | Vela s | Chrome s | Vela tokens | Chrome tokens |
|---|---|---|---|---|---|---|
| hockey: search a table | 5 of 5 | 5 of 5 | 7 | 15 | 54 | 135 |
| table: sort by salary | 5 of 5 | 5 of 5 | 11 | 23 | 82 | 183 |
| alert: shop with a JavaScript alert | 5 of 5 | 5 of 5 | 26 | 61 | 85 | 267 |
| npm: package page | 5 of 5 | 5 of 5 | 10 | 22 | 57 | 210 |
| stars: five-star books over two pages | 5 of 5 | 5 of 5 | 13 | 18 | 77 | 124 |
| shop: search, quantity, cart total | 5 of 5 | 5 of 5 | 29 | 77 | 107 | 327 |
| form: long form with date and pickers | 5 of 5 | 5 of 5 | 20 | 88 | 73 | 321 |
| repo: three facts on GitHub | 5 of 5 | 5 of 5 | 17 | 45 | 98 | 215 |
| widgets: async controls, frames, hover | 5 of 5 | 5 of 5 | 24 | 81 | 130 | 298 |
| clothes: two cheapest into the cart | 5 of 5 | 5 of 5 | 21 | 73 | 101 | 269 |
| quotes: count over pages, then look up | 5 of 5 | 5 of 5 | 14 | 33 | 94 | 181 |
| laptops: press Load more to the end | 5 of 5 | 5 of 5 | 25 | 29 | 102 | 176 |
| todo: add, edit, filter | 5 of 5 | 5 of 5 | 18 | 22 | 87 | 164 |
| paper: facts on arXiv | 5 of 5 | 5 of 5 | 8 | 14 | 54 | 125 |
| drop: drag, then a slider, in frames | 5 of 5 | 5 of 5 | 24 | 33 | 147 | 227 |

The first four were not used for tuning.

## What changed from 0.1.1

On the hard pages 0.1.1 failed 2 of 4 runs of `ticker`, by losing track of rows that redraw, and needed many steps for `ship`, `letter` and `stock`. Each cause now has a page in `tests/site`.

## Limits

- The hard pages were written for this benchmark by Vela's author. The unseen ones are different pages, but of the same kinds as the tuned ones.
- Five runs per task is still few: one task can move a whole row of the table.
- Both browsers ran at the same time on one laptop, four runs at once. That slows both.
- The first try of the `web-unseen` set stopped because the script could not read one reply. The script was fixed and the whole set was run again.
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
