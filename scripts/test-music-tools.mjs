import test from "node:test";
import assert from "node:assert/strict";
import { insertQueuedTracks, moveQueuedTrack } from "../web/music-tools.mjs";
test("play next inserts an album in disc order ahead of upcoming songs without changing history", () => {
  const q = ["old", "now", "later"];
  assert.deepEqual(insertQueuedTracks(q, 1, ["disc1", "disc2"], "next"), [
    "old",
    "now",
    "disc1",
    "disc2",
    "later",
  ]);
  assert.deepEqual(q, ["old", "now", "later"]);
  assert.deepEqual(insertQueuedTracks(q, 1, ["album"], "last"), [
    "old",
    "now",
    "later",
    "album",
  ]);
});
test("queues allow repeated recordings as separate entries and handle empty playback", () => {
  assert.deepEqual(insertQueuedTracks(["same", "same"], 0, ["same"], "next"), [
    "same",
    "same",
    "same",
  ]);
  assert.deepEqual(insertQueuedTracks([], -1, ["first", "second"], "next"), [
    "first",
    "second",
  ]);
});
test("reordering upcoming entries preserves the playing position and cannot move into history", () => {
  const q = ["past", "now", "next", "last"];
  assert.deepEqual(moveQueuedTrack(q, 1, 3, -1), [
    "past",
    "now",
    "last",
    "next",
  ]);
  assert.equal(moveQueuedTrack(q, 1, 2, -1), q);
  assert.equal(moveQueuedTrack(q, 1, 1, 1), q);
  assert.equal(moveQueuedTrack(q, 1, 3, 1), q);
});

import { restoreAudioPlayback } from "../web/music-tools.mjs";
class ResumeAudio extends EventTarget {
  duration = 120;
  currentTime = 0;
  calls = [];
  play() {
    this.calls.push(this.currentTime);
    return this.failure ? Promise.reject(this.failure) : Promise.resolve();
  }
  metadata() {
    this.dispatchEvent(new Event("loadedmetadata"));
  }
}
test("refresh recovery seeks before resuming and only attempts playback once", async () => {
  const audio = new ResumeAudio();
  let ready = 0;
  restoreAudioPlayback(audio, {
    position: 42.5,
    playing: true,
    onReady: () => ready++,
  });
  assert.deepEqual(audio.calls, []);
  audio.metadata();
  await new Promise((resolve) => setImmediate(resolve));
  audio.metadata();
  assert.equal(ready, 1);
  assert.deepEqual(audio.calls, [42.5]);
});
test("paused sessions restore position without starting playback", async () => {
  const audio = new ResumeAudio();
  restoreAudioPlayback(audio, { position: 35, playing: false });
  audio.metadata();
  await new Promise((resolve) => setImmediate(resolve));
  assert.equal(audio.currentTime, 35);
  assert.deepEqual(audio.calls, []);
});
test("blocked autoplay exposes recovery without losing the restored position", async () => {
  const audio = new ResumeAudio();
  audio.failure = Object.assign(new Error("Tap required"), {
    name: "NotAllowedError",
  });
  let blocked;
  restoreAudioPlayback(audio, {
    position: 72,
    playing: true,
    onBlocked: (error) => (blocked = error),
  });
  audio.metadata();
  await new Promise((resolve) => setImmediate(resolve));
  assert.equal(blocked.name, "NotAllowedError");
  assert.equal(audio.currentTime, 72);
});
test("song changes cancel stale restoration and positions clamp to the available duration", async () => {
  const audio = new ResumeAudio();
  const cancel = restoreAudioPlayback(audio, { position: 40, playing: true });
  cancel();
  audio.metadata();
  assert.equal(audio.currentTime, 0);
  restoreAudioPlayback(audio, {
    position: 500,
    playing: true,
    isCurrent: () => false,
  });
  audio.metadata();
  assert.equal(audio.currentTime, 0);
  restoreAudioPlayback(audio, { position: 500, playing: false });
  audio.metadata();
  assert.equal(audio.currentTime, 119.9);
  await new Promise((resolve) => setImmediate(resolve));
  assert.deepEqual(audio.calls, []);
});
import { inferredPosition, matchReferenceTracks } from "../web/music-tools.mjs";
const recordingId = "11111111-1111-1111-1111-111111111111",
  releaseId = "22222222-2222-2222-2222-222222222222";
test("matches untagged CD tracks using filenames, titles and durations, independent of file order", () => {
  const tracks = [
    {
      id: "4",
      name: "4 Rolled Away.aiff",
      title: "4 Rolled Away",
      duration: 90,
    },
    {
      id: "13",
      name: "13 Wide, Wide As The Ocean.aiff",
      title: "13 Wide, Wide As The Ocean",
      duration: 81,
    },
  ];
  const refs = [
    {
      title: "Wide, Wide as the Ocean",
      disc_number: 1,
      track_number: 13,
      duration: 81,
    },
    { title: "Rolled Away", disc_number: 1, track_number: 4, duration: 91 },
  ];
  const before = JSON.stringify(tracks);
  assert.deepEqual(
    matchReferenceTracks(tracks, refs).map((m) => m.index),
    [1, 0],
  );
  assert.equal(JSON.stringify(tracks), before);
  assert.equal(inferredPosition({ name: "02-03 Song.flac" }).disc, 2);
  assert.equal(inferredPosition({ name: "02-03 Song.flac" }).track, 3);
  assert.equal(
    inferredPosition({ name: "03 Song.flac", track_number: "7/12" }).track,
    7,
  );
  assert.equal(inferredPosition({ name: "Song.flac" }), null);
});
test("matching preserves disc positions, rejects ambiguous titles, duration mismatches and reusing reference tracks", () => {
  const refs = [
    { title: "Repeated", disc_number: 1, track_number: 1, duration: 80 },
    { title: "Repeated", disc_number: 2, track_number: 1, duration: 80 },
  ];
  assert.equal(
    matchReferenceTracks([{ title: "Repeated", duration: 80 }], refs)[0],
    null,
  );
  assert.equal(
    matchReferenceTracks(
      [{ title: "Repeated", track_number: "1", disc_number: 2, duration: 80 }],
      refs,
    )[0].index,
    1,
  );
  assert.equal(
    matchReferenceTracks([{ name: "1 Other.aiff", duration: 1000 }], refs)[0],
    null,
  );
  assert.equal(
    matchReferenceTracks(
      [
        { name: "1 Repeated.aiff", duration: 80 },
        { name: "1 Repeated.aiff", duration: 80 },
      ],
      [refs[0]],
    ).filter(Boolean).length,
    1,
  );
});
test("audio identification wins over incorrect tags without changing tracks; low confidence is not used for automatic alignment", () => {
  const tracks = [{ id: "a", title: "Wrong", track_number: "1", duration: 30 }],
    refs = [
      { title: "Wrong", disc_number: 1, track_number: 1, duration: 30 },
      {
        title: "Real",
        recording_id: recordingId,
        disc_number: 1,
        track_number: 2,
        duration: 30,
      },
    ];
  assert.equal(
    matchReferenceTracks(
      tracks,
      refs,
      new Map([["a", [{ id: recordingId, score: 0.95 }]]]),
    )[0].index,
    1,
  );
  assert.equal(
    matchReferenceTracks(
      tracks,
      refs,
      new Map([["a", [{ id: recordingId, score: 0.2 }]]]),
    )[0].index,
    0,
  );
});
function fixture(t, fetcher) {
  const db = new DatabaseSync(":memory:");
  t.after(() => db.close());
  db.exec(
    "CREATE TABLE music_tracks(id TEXT,hash TEXT,original TEXT,status TEXT);INSERT INTO music_tracks VALUES('track','sha256','originals/one.aiff','ready')",
  );
  let prints = 0;
  const client = createAcoustId({
    db,
    storage: async () => "/music",
    assertAvailable: async () => {},
    tool: async () => "/tool/fpcalc",
    fingerprint: async (file) => {
      assert.equal(file, "/music/originals/one.aiff");
      prints++;
      return { duration: 81.4, fingerprint: "private-fingerprint" };
    },
    fetcher,
    interval: 1,
  });
  return { db, client, prints: () => prints };
}
test("smart placement matches unique titles and normalized performer credits when MusicBrainz has no durations or file positions", async () => {
  const { suggestWorkbenchPlacements } = await import("../web/music-tools.mjs");
  const file = {
    id: "file",
    title: "Edelweiss",
    artist: "Romantic Strings & Orchestra",
    album: "Reader’s Digest: Till the End of Time",
    duration: 214,
  };
  const r = {
    title: "Till The End Of Time (Glorious Melodies)",
    tracks: [
      {
        title: "Edelweiss",
        artist: "The Romantic Strings Orchestra",
        disc_number: 4,
        track_number: 21,
        duration: 0,
      },
    ],
  };
  const result = suggestWorkbenchPlacements([file], r, [""]);
  assert.equal(result.placements.length, 1);
  assert.equal(result.placements[0].index, 0);
  assert.match(
    result.placements[0].basis,
    /performer matches.*duration unavailable/,
  );
});
test("smart placement never replaces existing placements or arbitrarily chooses duplicate files or repeated release titles", async () => {
  const { suggestWorkbenchPlacements } = await import("../web/music-tools.mjs");
  const a = { id: "a", title: "Same", artist: "Singer" },
    b = { ...a, id: "b" },
    r = { tracks: [{ title: "Same", artist: "Singer" }] };
  assert.equal(
    suggestWorkbenchPlacements([a], r, ["occupied"]).placements.length,
    0,
  );
  assert.equal(
    suggestWorkbenchPlacements([a, b], r, [""]).placements.length,
    0,
  );
  assert.equal(
    suggestWorkbenchPlacements([a], { tracks: [...r.tracks, ...r.tracks] }, [
      "",
      "",
    ]).placements.length,
    0,
  );
});
test("smart placement leaves different performers and incompatible durations for review while preserving fingerprint warnings", async () => {
  const { suggestWorkbenchPlacements } = await import("../web/music-tools.mjs");
  const t = { id: "file", title: "Song", artist: "Singer", duration: 100 },
    r = { tracks: [{ title: "Song", artist: "Other singer", duration: 100 }] };
  assert.equal(suggestWorkbenchPlacements([t], r, [""]).placements.length, 0);
  r.tracks[0] = { title: "Song", artist: "Singer", duration: 180 };
  assert.equal(suggestWorkbenchPlacements([t], r, [""]).placements.length, 0);
  r.tracks[0] = { title: "Song", artist: "Singer", recording_id: "release" };
  const p = suggestWorkbenchPlacements(
    [t],
    r,
    [""],
    new Map([["file", [{ id: "other", score: 0.99 }]]]),
  ).placements[0];
  assert.equal(p.conflict, true);
  assert.match(p.basis, /another recording/);
});
test("smart recording identity can place retagged audio and related title guesses remain review-only", async () => {
  const { suggestWorkbenchPlacements } = await import("../web/music-tools.mjs");
  const t = { id: "file", title: "Unknown", artist: "Unknown artist" },
    r = { tracks: [{ title: "Known", artist: "Singer", recording_id: "rec" }] };
  assert.equal(
    suggestWorkbenchPlacements(
      [t],
      r,
      [""],
      new Map([["file", [{ id: "rec", score: 0.98 }]]]),
    ).placements.length,
    1,
  );
  const guess = suggestWorkbenchPlacements(
    [{ id: "x", title: "Love Song from the Movie", artist: "Singer" }],
    { tracks: [{ title: "Love Song", artist: "Singer" }] },
    [""],
  );
  assert.equal(guess.placements.length, 0);
});

test("smart subtitle variants require album or duration support and never strip performance versions", async () => {
  const { suggestWorkbenchPlacements } = await import("../web/music-tools.mjs");
  const f = {
      id: "x",
      title: "Clair de Lune (Moonlight)",
      artist: "Orchestra",
      album: "Album",
    },
    r = {
      title: "Album",
      tracks: [{ title: "Clair de Lune", artist: "Orchestra", duration: 0 }],
    };
  assert.equal(suggestWorkbenchPlacements([f], r, [""]).placements.length, 1);
  f.title = "Clair de Lune (Live)";
  assert.equal(suggestWorkbenchPlacements([f], r, [""]).placements.length, 0);
});
