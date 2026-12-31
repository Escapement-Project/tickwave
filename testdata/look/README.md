# What `crates/look` says, and leaves out

Each file here is a table of small captures for one of the crate's rules, with what the rule says of each
channel. `crates/look/tests/tables.rs` draws the captures, writes each as a recording and reads it back.
Every rule has captures where it speaks and captures where it can't tell and says nothing: `null`, or an
empty list.

| File | Rule | A channel's answer |
| --- | --- | --- |
| `edges.json` | the edges by themselves, and where a channel wasn't seen | `starts`, `count`, the `first` twelve as `[tick, whether it rises]` and the `last`, the time `low` and `high`; or the `samples` and the `range`, `[least, most, mean]`; and `unseen`: how often, for how many `ticks`, how many `samples` the capture says were lost, and the `first` twelve |
| `lengths.json` | pulse lengths by class, low, high and together | `[count, least, most, median, total, first]` for each class |
| `lasts.json` | the pulses unlike the rest by how long they last, and the row of dots that shows them | `odd`, and for a row with a `grid`, `dots` and `marks` |
| `mixed.json` | whether one figure stands for a set of lengths, `mixed`, and what they come to | `mixed`, and `figures` as `[count, least, p5, median, p95, most, mean]` |
| `stretches.json` | bursts, the pauses between them, and which are alike | `count`, the shortest and the longest of the `pauses`, `kinds` and `others`; a kind's `classes` are `[count, median]` |
| `unit.json` | the unit a line's lengths are whole multiples of | `ticks`, `pulses`, `odd`, `places`, `at` and `sure`: whether what doesn't belong surely begins there |
| `extra.json` | an edge that was probably not on the wire | `[at, short, until]` for each |
| `swings.json` | an analog channel's rises and falls between two values | `[count, least, most, first]`, or for those that turned back `[count, least, most, farthest, where]`, and how many are `open` or go `across` lost samples |
| `rests.json` | the two values an analog channel rests at, and the levels a digital one worked out from it starts on | `rests` and `between` |
| `levels.json` | the levels an analog channel keeps, and its bursts | `samples`, `kept` and `bursts`, whose `between` are `[count, level, from]` |
| `follows.json` | which channel follows which | for the whole recording, a list of `channel`, `leader`, `after` and `picks_up` |
| `beside.json` | whose edges the row's `places` lie beside, with those that are `unsure` | `near`, `of`, `within` and `median`, or `"chance"` |
| `healthy.json` | all but the lengths | for the whole recording, each statement made, as `"channel: rule"`: captures with nothing wrong in them |

A recording ticks at 1 GHz and ends 1,000 ticks after its last edge or sample. Its channels are in the
order of their names, so a channel's name has to sort after its leader's. A channel gives:

- `wave`: its levels one after another, from an edge at tick `from`, the first of them high unless it
  `starts` high. A number is one level's length in ticks. `[times, parts...]` is parts repeated, which
  may hold more of the same. `{"any": [least, most], "times": n}` is `n` lengths in no order, the same in
  each run. `{"lost": [known, lost, known], "then": "high"}` is samples lost, with the level known for so
  long before and after, `high` or `low` when it's known again. With `lost_until`, it isn't known from
  tick 0 to that tick, and is low then.
- or `samples`: `{"value": v, "times": n, "noise": by}` is `n` samples, each within `by` of `v`, and
  `{"missing": n}` samples that are missing, and `{"paused": n}` ticks for which none were taken.
- or `after`: it changes after another channel's edges, `by` a range of ticks, after its `rises`, its
  `falls` or all of them, and after one in `one_in` of those, taken in no order. With `lasts`, each
  change is a pulse of a length in that range.
- `ticks`, optionally: how many ticks of its own source there are to one of the recording's.
- `ends`, optionally: the tick of its source that its level is known to. With no `samples` and 0 here, it's
  a line that is never known.

`mixed.json` has lengths in place of channels, and says how at its top. In `swings.json` a row also gives the
two values, `between`, and in `rests.json` how far apart its scale tells values, `apart`.

`expect` names only what it checks. A number matches to a millionth, or `by` so much of `near` in
`{"near": n, "by": m}`. Expected values are worked out from the wave.

`relay.tickwave` is the docs' example: a serial line that a relay's edges put spikes on.

`answers/` holds what `tickwave look` writes of four captures, and of two held against each other, word for
word. `TICKWAVE_EXPECTED=overwrite cargo test -p escapement-tickwave-cli --test look --test against` writes
them again.
