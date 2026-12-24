# The chart recipe's fixture

`tickwave chart clock.chart.toml` writes `clock-rate.chart.json` and `clock-period.chart.json`
from the recording and its two sidecars here. The CLI's tests (`crates/cli/tests/chart.rs`) hold
what it writes to those two files, and the web's (`web/test/chart-recipe.test.ts`) parse them with
the chart's own parser. The expected files are written by hand from the inputs: the rates by the
readouts' rule for a mean of 64 periods, and the periods in µs from the decoder's ns.

| File | What it holds |
| --- | --- |
| `clock.tickwave` | CLK on a 1 GS/s axis: four sessions 2 ms apart, each 100 periods of 100, 50, 40 and 20 ns. No decode record. |
| `clock.annotations.toml` | The `clock` decoder, and aliases of three sessions' examples with the clock asked for in `values`; an alias of a session and a hand-written annotation, which the recipe doesn't pick. |
| `clock-b.annotations.toml` | The same decoder, and aliases of two examples, for a second series. |
| `clock.chart.toml` | The recipe: x the value `asked`, y the example's measure in one chart and its `period` in µs in the other. |
| `keys.json` | tickwave-chart/1's series keys. The web parser's list and the CLI's are each held to it. |
| `refused.json` | Charts a page refuses, and its words for each. The web parser and the CLI's check before it writes are each held to it. |

To write the recording again:

```sh
TICKWAVE_FIXTURES=write cargo test -p escapement-tickwave-cli --test chart the_fixture_recording
```

Its content id changes only where its bytes do; the sidecars' `recording_id` then needs the new one.
