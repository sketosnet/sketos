// Queue positions, rather than song IDs, distinguish repeated songs.
export function insertQueuedTracks(queue, cursor, items, where = "last") {
  const next = queue.slice(),
    index = where === "next" ? Math.max(0, cursor + 1) : next.length;
  next.splice(index, 0, ...items);
  return next;
}
export function moveQueuedTrack(queue, cursor, index, direction) {
  const target = index + direction;
  if (
    index <= cursor ||
    target <= cursor ||
    index < 0 ||
    index >= queue.length ||
    target < 0 ||
    target >= queue.length
  )
    return queue;
  const next = queue.slice();
  [next[index], next[target]] = [next[target], next[index]];
  return next;
}
// Seek before attempting playback; metadata events can arrive after a song change.
export function restoreAudioPlayback(
  audio,
  {
    position = 0,
    playing = false,
    isCurrent = () => true,
    onReady = () => {},
    onBlocked = () => {},
  } = {},
) {
  let cancelled = false;
  const ready = () => {
    audio.removeEventListener("loadedmetadata", ready);
    if (cancelled || !isCurrent()) return;
    if (Number.isFinite(position) && Number.isFinite(audio.duration))
      audio.currentTime = Math.max(
        0,
        Math.min(position, Math.max(0, audio.duration - 0.1)),
      );
    onReady();
    if (playing)
      Promise.resolve()
        .then(() => {
          if (!cancelled && isCurrent()) return audio.play();
        })
        .catch((error) => {
          if (!cancelled && isCurrent()) onBlocked(error);
        });
  };
  audio.addEventListener("loadedmetadata", ready);
  return () => {
    cancelled = true;
    audio.removeEventListener("loadedmetadata", ready);
  };
}
// Technical evidence only: encoding details cannot establish the quality of the source master.
export function audioDetails(track) {
  let m = {};
  try {
    m = JSON.parse(track.metadata_json || "{}");
  } catch {}
  const a = m.streams?.find((s) => s.codec_type === "audio") || {};
  const codec = String(track.codec || a.codec_name || "").toLowerCase();
  return {
    codec,
    lossless: /^(flac|alac|wavpack|ape|tta|pcm_|truehd)/.test(codec),
    bitrate: Number(a.bit_rate || m.format?.bit_rate) || 0,
    rate: Number(a.sample_rate) || 0,
    bits: Number(a.bits_per_raw_sample || a.bits_per_sample) || 0,
    channels: Number(a.channels) || 0,
  };
}
export function compareAudioQuality(left, right) {
  if (!left || !right) return null;
  const a = audioDetails(left),
    b = audioDetails(right);
  if (!a.codec || !b.codec || a.channels !== b.channels || !a.channels)
    return null;
  if (a.lossless !== b.lossless)
    return {
      side: a.lossless ? "left" : "right",
      reason:
        "Lossless encoding; the other version uses lossy compression. Source quality is unknown.",
    };
  if (
    !a.lossless &&
    a.codec === b.codec &&
    a.bitrate &&
    b.bitrate &&
    Math.max(a.bitrate, b.bitrate) / Math.min(a.bitrate, b.bitrate) >= 1.2
  )
    return {
      side: a.bitrate > b.bitrate ? "left" : "right",
      reason: `Higher ${a.codec.toUpperCase()} bitrate (${Math.round(Math.max(a.bitrate, b.bitrate) / 1000)} vs ${Math.round(Math.min(a.bitrate, b.bitrate) / 1000)} kbps). Source quality is unknown.`,
    };
  return null;
}

// Matches are proposals only; never write inferred positions to the catalog here.
export function inferredPosition(track) {
  const tagged = parseInt(track.track_number);
  if (tagged > 0)
    return {
      disc: Number(track.disc_number) || 1,
      track: tagged,
      source: "tags",
    };
  const name = String(track.name || track.title || "").replace(/^.*[\\/]/, "");
  const multi = name.match(
    /^(?:cd|disc)?\s*(\d{1,2})[-_.](\d{1,3})(?:\s|[._-])/i,
  );
  if (multi)
    return {
      disc: Number(multi[1]),
      track: Number(multi[2]),
      source: "filename",
    };
  const number = name.match(/^(\d{1,3})(?:\s+|[._-]\s*)\S/);
  return number && Number(number[1]) > 0
    ? {
        disc: Number(track.disc_number) || 1,
        track: Number(number[1]),
        source: "filename",
      }
    : null;
}
const normalized = (value) =>
  String(value || "")
    .replace(/\.(aiff?|mp3|flac|m4a|wav|ogg|opus)$/i, "")
    .replace(/^(?:(?:cd|disc)?\s*\d{1,2}[-_.])?\d{1,3}(?:\s+|[._-]\s*)/i, "")
    .normalize("NFKD")
    .replace(/\p{M}/gu, "")
    .toLowerCase()
    .replace(/[^\p{L}\p{N}]/gu, "");
const similarDuration = (a, b) =>
  !a.duration ||
  !b.duration ||
  Math.abs(a.duration - b.duration) <=
    Math.max(3, Math.min(a.duration, b.duration) * 0.03);
export function matchReferenceTracks(tracks, references, audio = new Map()) {
  const used = new Set(),
    out = tracks.map(() => null);
  function pass(find) {
    tracks.forEach((t, i) => {
      if (out[i]) return;
      const candidates = references
        .map((r, index) => ({ r, index }))
        .filter(({ r, index }) => !used.has(index) && find(t, r));
      if (candidates.length === 1) {
        out[i] = { index: candidates[0].index, basis: find.basis };
        used.add(candidates[0].index);
      }
    });
  }
  const recording = (t, r) =>
    (audio.get(t.id) || []).some(
      (a) => a.score >= 0.8 && a.id === r.recording_id,
    );
  recording.basis = "audio fingerprint";
  pass(recording);
  const title = (t, r) =>
    normalized(t.title || t.name) &&
    normalized(t.title || t.name) === normalized(r.title) &&
    similarDuration(t, r);
  title.basis = "title and duration";
  pass(title);
  const position = (t, r) => {
    const p = inferredPosition(t);
    return (
      p &&
      p.disc === r.disc_number &&
      p.track === Number(r.track_number) &&
      similarDuration(t, r)
    );
  };
  position.basis = "disc / track and duration";
  pass(position);
  return out;
}

// Shared by album browsing and editing; recording identity does not depend on padding length.
export function alignRecordingTracks(
  tracks,
  release,
  evidence = new Map(),
  saved = null,
) {
  const refs = release?.tracks || [],
    mappings = refs.map(() => ""),
    basis = mappings.map(() => "");
  const strong = (t) =>
    (evidence.get(t.id) || []).filter((r) => r.score >= 0.8);
  // Saved release assignments are user decisions. Audio identification remains a suggestion.
  if (saved?.release.id === release?.id)
    for (const m of saved.mappings) {
      const t = tracks.find((t) => t.id === m.trackId);
      if (!t || !refs[m.index] || mappings[m.index] || mappings.includes(t.id))
        continue;
      const records = strong(t),
        conflict =
          records.length &&
          !records.some((r) => r.id === refs[m.index].recording_id);
      mappings[m.index] = t.id;
      basis[m.index] = conflict
        ? "Confirmed release match · audio suggests " +
          (records[0].title || "a different recording")
        : "Confirmed release match";
    }
  // A known album's complete track metadata can place a file even when AcoustID
  // links the audio to another recording. Keep that disagreement as review evidence.
  const albumName = (value) =>
    String(value || "")
      .normalize("NFKD")
      .replace(/\p{M}/gu, "")
      .toLowerCase()
      .replace(/[^\p{L}\p{N}]/gu, "");
  const metadataMatch = (t, r) => {
    const position = inferredPosition(t);
    return (
      albumName(t.album) &&
      albumName(t.album) === albumName(release?.title) &&
      normalized(t.title || t.name) &&
      normalized(t.title || t.name) === normalized(r.title) &&
      position &&
      position.disc === Number(r.disc_number) &&
      position.track === Number(r.track_number) &&
      Number.isFinite(t.duration) &&
      t.duration > 0 &&
      Number.isFinite(r.duration) &&
      r.duration > 0 &&
      similarDuration(t, r)
    );
  };
  const remaining = tracks.filter((t) => !mappings.includes(t.id));
  const candidates = new Map(
    remaining.map((t) => [
      t.id,
      refs.flatMap((r, index) =>
        !mappings[index] && metadataMatch(t, r) ? [index] : [],
      ),
    ]),
  );
  for (const t of remaining) {
    const slots = candidates.get(t.id);
    if (slots.length !== 1) continue;
    const index = slots[0];
    // Do not choose arbitrarily between multiple files or repeated release slots.
    if (
      [...candidates.values()].filter((indices) => indices.includes(index))
        .length !== 1
    )
      continue;
    const conflict =
      strong(t).length &&
      !strong(t).some((r) => r.id === refs[index].recording_id);
    mappings[index] = t.id;
    basis[index] =
      "Album, title, disc / track and duration" +
      (conflict ? " · fingerprint disagrees" : "");
  }
  for (const t of tracks) {
    if (mappings.includes(t.id)) continue;
    const ids = strong(t);
    if (!ids.length) continue;
    const slots = refs
      .map((r, index) => ({ r, index }))
      .filter(
        ({ r, index }) =>
          !mappings[index] && ids.some((a) => a.id === r.recording_id),
      );
    if (slots.length === 1) {
      mappings[slots[0].index] = t.id;
      basis[slots[0].index] = "audio fingerprint";
    }
  }
  const free = tracks.filter(
      (t) =>
        !mappings.includes(t.id) &&
        !strong(t).length &&
        !saved?.knownTrackIds?.includes(t.id),
    ),
    slots = refs
      .map((r, index) => ({ ...r, index }))
      .filter((r) => !mappings[r.index]);
  const matches = matchReferenceTracks(free, slots, evidence);
  matches.forEach((m, i) => {
    if (m) {
      const n = slots[m.index].index;
      mappings[n] = free[i].id;
      basis[n] = m.basis;
    }
  });
  return { mappings, basis };
}
export function sharedRecordingVersions(
  tracks,
  release,
  mappings,
  evidence,
  rejectedPairs = [],
) {
  const groups = new Map(),
    used = new Set(mappings.filter(Boolean));
  for (const t of tracks) {
    if (used.has(t.id)) continue;
    const strong = (evidence.get(t.id) || []).filter((r) => r.score >= 0.8),
      slots = (release?.tracks || [])
        .map((r, index) => ({ r, index }))
        .filter(({ r }) => strong.some((m) => m.id === r.recording_id));
    if (slots.length !== 1) continue;
    const { index } = slots[0],
      main = mappings[index];
    if (!main) continue;
    if (!groups.has(index)) groups.set(index, []);
    groups
      .get(index)
      .push({
        track: t,
        rejected: rejectedPairs.some(
          (p) =>
            [p.first_id, p.second_id].includes(main) &&
            [p.first_id, p.second_id].includes(t.id),
        ),
      });
  }
  return groups;
}

// Cached no-match results are completed checks too; only missing/failed work needs another scan.
export function needsAlbumSongScan(track, homemade = false) {
  if (track.status !== "ready" || track.deleted_at) return false;
  const local = track.fingerprint?.status;
  if (!["ready", "skipped"].includes(local)) return true;
  if (homemade || local === "skipped") return false;
  return (
    !track.identification &&
    !["matched", "no-match", "duplicate-covered"].includes(
      track.fingerprint?.identification?.status,
    )
  );
}

export function bestReleaseCandidate(candidates, used = new Set()) {
  const rank = (c) =>
    (({
      "direct release fingerprint": 3,
      "local audio fingerprint": 3,
      "identified MusicBrainz recording": 3,
      "confirmed release track": 2,
    })[c.basis] || 1) *
      2 +
    Number(c.artistMatches);
  const ranked = candidates
    .filter((c) => !used.has(c.track.id))
    .sort((a, b) => rank(b) - rank(a));
  let best = ranked[0];
  for (const c of ranked)
    if (
      rank(c) === rank(best) &&
      compareAudioQuality(best.track, c.track)?.side === "right"
    )
      best = c;
  return best;
}
export function bulkReleaseCandidate(candidate) {
  return (
    candidate.bulkEligible === true ||
    (candidate.bulkEligible !== false &&
      [
        "local audio fingerprint",
        "identified MusicBrainz recording",
        "confirmed release track",
        "direct release fingerprint",
      ].includes(candidate.basis))
  );
}
export function selectReleaseMoves(slots) {
  const used = new Set(),
    choices = [];
  for (const slot of slots) {
    if (slot.trackId) continue;
    const best = bestReleaseCandidate(
      (slot.candidates || []).filter(bulkReleaseCandidate),
      used,
    );
    if (best) {
      used.add(best.track.id);
      choices.push({
        index: slot.index,
        trackId: best.track.id,
        revision: best.track.catalog_revision,
      });
    }
  }
  return choices;
}

export function releaseSlotEvidence(track, slot, records = []) {
  if (!track)
    return {
      status: "missing",
      label: "No file selected",
      score: null,
      detail: "Choose a file to compare with this release track.",
    };
  if (!slot?.recording_id)
    return {
      status: "unknown",
      label: "No recording ID on release",
      score: null,
      detail: "This release does not supply a recording ID for this slot.",
    };
  const valid = records.filter(
      (r) =>
        typeof r.score === "number" &&
        Number.isFinite(r.score) &&
        r.score >= 0 &&
        r.score <= 1,
    ),
    matches = valid
      .filter((r) => r.id === slot.recording_id)
      .sort((a, b) => b.score - a.score),
    percent = (n) => (n * 100).toFixed(1).replace(/\.0$/, "");
  if (matches.length) {
    const score = matches[0].score,
      difference =
        track.duration > 0 && slot.duration > 0
          ? track.duration - slot.duration
          : null;
    return {
      status: score >= 0.8 ? "match" : "weak",
      label: `${percent(score)}% AcoustID match${score < 0.8 ? " · weak" : ""}`,
      score,
      detail:
        "Same MusicBrainz recording as this release track. This is an identification score, not a percentage of identical audio." +
        (difference !== null && Math.abs(difference) >= 0.1
          ? ` File is ${Math.abs(difference).toFixed(1)}s ${difference > 0 ? "longer" : "shorter"} than the release duration.`
          : ""),
      recordingId: slot.recording_id,
    };
  }
  const other = [...valid].sort((a, b) => b.score - a.score)[0];
  if (other)
    return {
      status: "conflict",
      label: "No fingerprint score for this recording",
      score: null,
      alternative: {
        id: other.id,
        title: other.title,
        artist: other.artist,
        score: other.score,
      },
      detail: `AcoustID did not return the selected release recording. It suggests ${other.title || "another recording"}${other.artist ? " — " + other.artist : ""} (${percent(other.score)}%). That score does not match this release slot. Your selected placement is preserved.`,
      recordingId: slot.recording_id,
    };
  const identification = track.fingerprint?.identification;
  if (identification?.status === "duplicate-covered")
    return {
      status: "covered",
      label: "Covered by another scanned version",
      score: null,
      detail:
        "No individual AcoustID score for this file. Its online scan was skipped because a strong local fingerprint match was already scanned.",
    };
  const checked =
    track.identification ||
    ["matched", "no-match"].includes(identification?.status);
  return {
    status: "unknown",
    label: checked ? "No AcoustID match found" : "Not identified online",
    score: null,
    detail: checked
      ? "No recording result identifies this release track."
      : "A local fingerprint alone does not provide a match score for this release recording.",
  };
}

export function albumScanSummary(
  tracks,
  homemade = false,
  total = tracks.length,
) {
  const ready = tracks.filter((t) => t.status === "ready" && !t.deleted_at),
    checked = ready.filter((t) => !needsAlbumSongScan(t, homemade)).length,
    covered = ready.filter(
      (t) => t.fingerprint?.identification?.status === "duplicate-covered",
    ).length,
    noMatch = ready.filter(
      (t) => t.fingerprint?.identification?.status === "no-match",
    ).length;
  total = Math.max(total, ready.length);
  const pending = Math.max(0, total - checked);
  let label = checked
    ? `Songs checked · ${checked} / ${total}`
    : `Not scanned · 0 / ${total} checked`;
  if (homemade) label += " · local fingerprints only";
  else if (noMatch)
    label +=
      noMatch === total
        ? " · no online matches found"
        : ` · ${noMatch} without an online match`;
  if (covered)
    label += ` · ${covered} duplicate ${covered === 1 ? "lookup" : "lookups"} covered`;
  return { total, checked, pending, covered, noMatch, label };
}

// Ranking uses metadata evidence, not a fabricated audio-fingerprint percentage.
export function suggestWorkbenchPlacements(
  files,
  release,
  mappings,
  evidence = new Map(),
  album = {},
) {
  const text = (value) =>
    String(value || "")
      .normalize("NFKD")
      .replace(/\p{M}/gu, "")
      .toLowerCase()
      .replace(/[^\p{L}\p{N}]+/gu, " ")
      .trim();
  const title = (value) => text(value).replace(/\s+/g, "");
  const titleVariants = (value) => {
    const raw = String(value || "");
    const variants = [raw, raw.replace(/^medley:\s*/i, "")];
    if (
      !/\b(live|remix|instrumental|acoustic|karaoke|mono|stereo|alternate|version|edit|remaster)\b/i.test(
        raw,
      )
    )
      variants.push(
        raw.replace(/\s+[\[(].*?[\])]\s*$/, ""),
        raw.replace(/\s+from\s+.+$/i, ""),
      );
    return new Set(variants.map(title).filter(Boolean));
  };
  const artist = (value) =>
    text(value)
      .replace(/\borch\b/g, "orchestra")
      .split(" ")
      .filter((v) => v && !["the", "and"].includes(v))
      .sort()
      .join(" ");
  const albumTitle = (value) =>
    title(
      String(value || "")
        .replace(/reader[’']?s\s+digest\s*:?/gi, "")
        .replace(/\([^)]*\)/g, ""),
    );
  const generic = (value) =>
    !value ||
    /^(unknown artist|various artists|various|unknown)$/.test(text(value));
  const tokens = (value) => new Set(text(value).split(" ").filter(Boolean));
  const similarity = (a, b) => {
    if (title(a) === title(b)) return 1;
    const x = tokens(a),
      y = tokens(b),
      same = [...x].filter((v) => y.has(v)).length;
    return x.size + y.size ? (2 * same) / (x.size + y.size) : 0;
  };
  const used = new Set(mappings.filter(Boolean)),
    byFile = new Map();
  for (const file of files) {
    if (used.has(file.id)) continue;
    const records = (evidence.get(file.id) || []).filter((r) => r.score >= 0.8),
      candidates = [];
    for (const [index, slot] of (release?.tracks || []).entries()) {
      if (mappings[index]) continue;
      const exact =
          Boolean(title(file.title || file.name)) &&
          title(file.title || file.name) === title(slot.title),
        fuzzy = similarity(file.title || file.name, slot.title),
        record =
          slot.recording_id && records.some((r) => r.id === slot.recording_id),
        variant = [...titleVariants(file.title || file.name)].some((v) =>
          titleVariants(slot.title).has(v),
        );
      if (!record && !exact && !variant && fuzzy < 0.45) continue;
      const performer = slot.artist || release.artist,
        artistKnown = !generic(file.artist) && !generic(performer),
        artistMatch = artistKnown && artist(file.artist) === artist(performer),
        artistConflict = artistKnown && !artistMatch;
      const sameAlbum =
        Boolean(albumTitle(file.album || album.title)) &&
        albumTitle(file.album || album.title) === albumTitle(release.title);
      const hasDuration =
          Number.isFinite(file.duration) &&
          file.duration > 0 &&
          Number.isFinite(slot.duration) &&
          slot.duration > 0,
        difference = hasDuration
          ? Math.abs(file.duration - slot.duration)
          : null,
        durationMatch =
          hasDuration &&
          difference <=
            Math.max(
              5,
              Math.min(12, Math.min(file.duration, slot.duration) * 0.05),
            );
      const conflict = Boolean(slot.recording_id && records.length && !record),
        reasons = [];
      let score = 0,
        eligible = false;
      if (record) {
        score = 110;
        eligible = true;
        reasons.push("Same identified MusicBrainz recording");
      } else {
        score = exact ? 60 : variant ? 57 : Math.round(fuzzy * 45);
        reasons.push(
          exact
            ? "Exact title"
            : variant
              ? "Title agrees without subtitle / source work"
              : "Similar title",
        );
        if (artistMatch) {
          score += 25;
          reasons.push("performer matches");
        } else if (artistConflict) {
          score -= 25;
          reasons.push("different performer — review");
        }
        if (sameAlbum) {
          score += 10;
          reasons.push("album matches");
        }
        if (durationMatch) {
          score += 10;
          reasons.push("duration agrees");
        } else if (hasDuration) {
          score -= 25;
          reasons.push(
            `${difference.toFixed(1)}s duration difference — review`,
          );
        } else reasons.push("release duration unavailable");
        eligible = Boolean(
          (exact || (variant && (sameAlbum || durationMatch))) &&
          !artistConflict &&
          (!hasDuration || durationMatch) &&
          (artistMatch || (sameAlbum && durationMatch)),
        );
        if (conflict)
          reasons.push(
            "AcoustID suggests another recording — review warning kept",
          );
      }
      candidates.push({
        trackId: file.id,
        index,
        score,
        eligible,
        conflict,
        basis: reasons.join(" · "),
      });
    }
    byFile.set(
      file.id,
      candidates.sort((a, b) => b.score - a.score || a.index - b.index),
    );
  }
  const placements = [];
  for (const candidates of byFile.values()) {
    const best = candidates[0];
    if (
      !best?.eligible ||
      (candidates[1] && best.score - candidates[1].score < 10)
    )
      continue;
    const competition = [...byFile.values()]
      .flatMap((list) =>
        list.filter(
          (c) => c.index === best.index && c.trackId !== best.trackId,
        ),
      )
      .sort((a, b) => b.score - a.score);
    if (competition[0] && best.score - competition[0].score < 10) continue;
    placements.push(best);
  }
  return { placements, byFile };
}

export function normalizeAlbumFilters(value = {}) {
  value = value && typeof value === "object" ? value : {};
  const choices = {
    release: ["all", "unconfirmed", "confirmed", "missing"],
    scan: ["all", "never", "queued", "pending", "complete"],
    homemade: ["all", "exclude", "only"],
  };
  return Object.fromEntries(
    Object.entries(choices).map(([key, allowed]) => [
      key,
      allowed.includes(value[key]) ? value[key] : "all",
    ]),
  );
}

// Store already-compressed audio in a ZIP archive. Blob parts preserve the
// individual downloads without building one giant JavaScript ArrayBuffer.
export async function albumArchive(entries) {
  const max32=0xffffffffn,encoder=new TextEncoder(),parts=[],directory=[];
  const crcTable=Uint32Array.from({length:256},(_,n)=>{for(let i=0;i<8;i++)n=(n&1)?0xedb88320^(n>>>1):n>>>1;return n>>>0;});
  let offset=0n,directorySize=0n;
  function record(length,write){const bytes=new Uint8Array(length);write(new DataView(bytes.buffer));return bytes;}
  const u16=(d,p,n)=>d.setUint16(p,n,true),u32=(d,p,n)=>d.setUint32(p,Number(n),true),u64=(d,p,n)=>d.setBigUint64(p,n,true);
  const extra=values=>values.length?record(4+values.length*8,d=>{u16(d,0,1);u16(d,2,values.length*8);values.forEach((n,i)=>u64(d,4+i*8,n));}):new Uint8Array();
  for(const {name,blob} of entries){
    const filename=encoder.encode(name),size=BigInt(blob.size);if(filename.length>65535)throw Error("An album filename is too long.");
    let crc=0xffffffff;const reader=blob.stream().getReader();
    try{for(;;){const {value,done}=await reader.read();if(done)break;for(const byte of value)crc=crcTable[(crc^byte)&255]^(crc>>>8);}}finally{reader.releaseLock();}
    crc=(crc^0xffffffff)>>>0;
    const large=size>=max32,far=offset>=max32,localExtra=extra(large?[size,size]:[]),centralExtra=extra([...(large?[size,size]:[]),...(far?[offset]:[])]),version=large||far?45:20;
    const header=record(30,d=>{u32(d,0,0x04034b50);u16(d,4,version);u16(d,6,0x0800);u16(d,12,33);u32(d,14,crc);u32(d,18,large?max32:size);u32(d,22,large?max32:size);u16(d,26,filename.length);u16(d,28,localExtra.length);});
    const central=record(46,d=>{u32(d,0,0x02014b50);u16(d,4,version);u16(d,6,version);u16(d,8,0x0800);u16(d,14,33);u32(d,16,crc);u32(d,20,large?max32:size);u32(d,24,large?max32:size);u16(d,28,filename.length);u16(d,30,centralExtra.length);u32(d,42,far?max32:offset);});
    parts.push(header,filename,localExtra,blob);directory.push(central,filename,centralExtra);
    offset+=BigInt(header.length+filename.length+localExtra.length)+size;directorySize+=BigInt(central.length+filename.length+centralExtra.length);
  }
  const count=BigInt(entries.length),zip64=count>=65535n||offset>=max32||directorySize>=max32;
  parts.push(...directory);
  if(zip64){
    parts.push(record(56,d=>{u32(d,0,0x06064b50);u64(d,4,44n);u16(d,12,45);u16(d,14,45);u64(d,24,count);u64(d,32,count);u64(d,40,directorySize);u64(d,48,offset);}),record(20,d=>{u32(d,0,0x07064b50);u64(d,8,offset+directorySize);u32(d,16,1);}));
  }
  parts.push(record(22,d=>{u32(d,0,0x06054b50);u16(d,8,zip64?65535:Number(count));u16(d,10,zip64?65535:Number(count));u32(d,12,zip64?max32:directorySize);u32(d,16,zip64?max32:offset);}));
  return new Blob(parts,{type:"application/zip"});
}
