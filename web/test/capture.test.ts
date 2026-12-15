// What the Open page says of a capture as it converts it, from testdata/view/capture.json, which
// the native viewer's tests read too.

import { captureFacts, captureName, channelAbout, failed, leftOut, noChannels, passCount, passLabel, stored, took, unread } from "../../site/capture.ts";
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
});
