// What the Open page says of a capture as it converts it, from testdata/view/capture.json, which
// the native viewer's tests read too.

import { SELECT_FIRST, badTime, captureFacts, captureName, channelAbout, failed, leftOut, metaOf, noChannels, passCount, passLabel, stored, takenProblem, ticksOf, timeOf, took, unread } from "../../site/capture.ts";
import { runTable } from "./tables.ts";

runTable("capture", {
  capture_name: (a) => captureName(a.kind, a.stem, a.file),
  capture_facts: (a) => captureFacts(a.kind, a.channels, a.unitless),
  channel_about: (a) => channelAbout(a.analog, a.count),
  left_out: (a) => leftOut(a.skipped),
  no_channels: (a) => noChannels(a.name),
  unread: (a) => unread(a.kind, a.file, a.message),
  failed: (a) => failed(a.message, a.merging),
  pass_label: (a) => passLabel(a.pass, a.channel, a.merging),
  pass_count: (a) => passCount(a.taken, a.total),
  took: (a) => took(a.size, a.seconds, a.merged),
  stored: (a) => stored(a.codes),
  ticks_of: (a) => {
    const t = ticksOf(a.text, a.timebase);
    return t !== null && Number.isNaN(t) ? "unreadable" : t;
  },
  time_of: (a) => timeOf(a.ticks, a.timebase),
  bad_time: (a) => badTime(a.name),
  select_first: () => SELECT_FIRST,
  taken_problem: (a) => takenProblem(a.taken),
  meta_of: (a) => {
    const m = metaOf(a.text);
    return typeof m === "string" ? { refuse: m } : m;
  },
});
