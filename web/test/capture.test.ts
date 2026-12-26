// What the Open page says of a capture as it converts it, from testdata/view/capture.json, which
// the native viewer's tests read too.

import { MERGE_NOT_READY, SELECT_FIRST, addedUnopened, alignLabel, badTime, besideFacts, captureFacts, captureName, channelAbout, failed, inputName, leftOut, mergeReport, mergedName, mergingFacts, mergingHeading, metaOf, noChannels, notAdded, notMerged, notesIn, passCount, passLabel, recordingAbout, removeLabel, settingTime, skippedIn, stored, takenProblem, ticksOf, timeOf, took, trimmed, unread, unreadToAdd } from "../../site/capture.ts";
import { derivedAbout } from "../../site/derive.ts";
import { runTable } from "./tables.ts";

runTable("capture", {
  capture_name: (a) => captureName(a.kind, a.stem, a.file),
  capture_facts: (a) => captureFacts(a.kind, a.channels, a.unitless),
  channel_about: (a) => channelAbout(a.analog, a.count),
  derived_about: (a) => derivedAbout(a.derived),
  recording_about: (a) => recordingAbout(a.analog, a.unit),
  left_out: (a) => leftOut(a.skipped),
  skipped_in: (a) => skippedIn(a.skipped, a.input),
  notes_in: (a) => notesIn(a.notes, a.input),
  beside_facts: (a) => besideFacts(a.skipped, a.notes),
  no_channels: (a) => noChannels(a.name),
  unread: (a) => unread(a.kind, a.file, a.message),
  failed: (a) => failed(a.message, a.merging),
  pass_label: (a) => passLabel(a.pass, a.channel, a.merging),
  pass_count: (a) => passCount(a.taken, a.total),
  took: (a) => took(a.size, a.seconds, a.merged),
  merge_report: (a) => mergeReport(a.notes),
  stored: (a) => stored(a.codes),
  ticks_of: (a) => {
    const t = ticksOf(a.text, a.timebase);
    return t !== null && Number.isNaN(t) ? "unreadable" : t;
  },
  time_of: (a) => timeOf(a.ticks, a.timebase),
  trimmed: (a) => trimmed(a.channels, a.timebase),
  setting_time: (a) => settingTime(a.ticks, a.timebase),
  bad_time: (a) => badTime(a.name),
  select_first: () => SELECT_FIRST,
  taken_problem: (a) => takenProblem(a.taken),
  meta_of: (a) => {
    const m = metaOf(a.text);
    return typeof m === "string" ? { refuse: m } : m;
  },
  merging_heading: (a) => mergingHeading(a.n),
  merging_facts: (a) => mergingFacts(a.inputs),
  input_name: (a) => inputName(a.name, a.names),
  merged_name: (a) => mergedName(a.stems),
  align_label: (a) => alignLabel(a.name),
  remove_label: (a) => removeLabel(a.name),
  not_added: (a) => notAdded(a.message),
  unread_to_add: (a) => unreadToAdd(a.name, a.message),
  added_unopened: (a) => addedUnopened(a.name, a.message),
  not_merged: (a) => notMerged(a.message),
  merge_not_ready: () => MERGE_NOT_READY,
});
