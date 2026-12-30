// Shadowing and Dictation panels under the current Line (spec 5.9, 5.10).
import { Key, useShortcut } from "../shortcuts";
import { useCallback, useEffect, useRef, useState } from "react";
import { api, errorText, inTauri, mediaUrl } from "../api";
import { Icon } from "../Icons";
import { fmtTime } from "../lib";
import type { Dictation as Result, Line, Recording } from "../types";
import { useToast } from "../ui";

/** Peaks of a Recording's file, for a small waveform. */
async function peaks(path: string, n = 80): Promise<number[]> {
  const file = await (await fetch(mediaUrl(path))).arrayBuffer();
  // Only decodes: this context never opens the speakers.
  const data = (await new OfflineAudioContext(1, 1, 48_000).decodeAudioData(file)).getChannelData(0);
  const step = Math.max(1, Math.floor(data.length / n));
  const out: number[] = [];
  for (let i = 0; i < n; i++) {
    let m = 0;
    for (let j = i * step; j < Math.min(data.length, (i + 1) * step); j++) m = Math.max(m, Math.abs(data[j]));
    out.push(m);
  }
  const top = Math.max(...out, 0.01);
  return out.map((v) => v / top);
}

function Wave({ values }: { values: number[] }) {
  return (
    <svg className="wave" viewBox={`0 0 ${values.length * 3} 28`} preserveAspectRatio="none" aria-hidden="true">
      {values.map((v, i) => (
        <rect key={i} x={i * 3} y={14 - Math.max(1, v * 13)} width="2" height={Math.max(2, v * 26)} rx="1" />
      ))}
    </svg>
  );
}

const TICK_MS = 60;
const BARS = 60;
/** Below this peak (-40 dB) the microphone hears no voice. */
const SILENCE = 0.01;
const SILENT_MS = 2000;

/** What the microphone hears right now, moving from right to left, with the time so far. */
function LiveWave({ stream, onSilent }: { stream: MediaStream; onSilent: (silent: boolean) => void }) {
  const [bars, setBars] = useState<number[]>(() => Array(BARS).fill(0));
  const [ms, setMs] = useState(0);
  useEffect(() => {
    const ctx = new AudioContext();
    ctx.resume().catch(() => {});
    const ear = ctx.createAnalyser();
    ear.fftSize = 4096; // 85 ms at 48 kHz: nothing said between two ticks is missed.
    ctx.createMediaStreamSource(stream).connect(ear);
    const heard = new Float32Array(ear.fftSize);
    const start = performance.now();
    let voice = false;
    const t = window.setInterval(() => {
      ear.getFloatTimeDomainData(heard);
      const peak = heard.reduce((m, v) => Math.max(m, Math.abs(v)), 0);
      const now = performance.now() - start;
      voice ||= peak >= SILENCE;
      onSilent(!voice && now >= SILENT_MS);
      // The square root lifts a normal speaking voice to where it can be seen.
      setBars((b) => [...b.slice(1), Math.min(1, Math.sqrt(peak))]);
      setMs(now);
    }, TICK_MS);
    return () => {
      window.clearInterval(t);
      onSilent(false);
      ctx.close().catch(() => {});
    };
  }, [stream, onSilent]);
  return (
    <span className="live">
      <Wave values={bars} />
      <span className="num">{fmtTime(ms)}</span>
    </span>
  );
}

/** One Recording: hear it, see it, delete it. */
function Take({ take, name, label, busy, onPlay, onRemove }: { take: Recording; name: string; label: string; busy: boolean; onPlay: () => void; onRemove: () => void }) {
  const [wave, setWave] = useState<number[] | null>(null);
  useEffect(() => {
    let here = true;
    // Without its waveform a Recording can still be heard and deleted.
    peaks(take.path).then((w) => here && setWave(w), () => {});
    return () => void (here = false);
  }, [take.path]);
  return (
    <li>
      <button className="btn btn-quiet sm" type="button" aria-label={`Nghe ${name}`} disabled={busy} onClick={onPlay}>
        <Icon name="play" />
        {label}
      </button>
      <span className="take-wave">{wave && <Wave values={wave} />}</span>
      <button className="icon-btn sm" type="button" aria-label={`Xoá ${name}`} title="Xoá bản ghi này" onClick={onRemove}>
        <Icon name="trash" />
      </button>
    </li>
  );
}

const micDenied =
  "Không dùng được micro. Mở Settings của Windows → Privacy & security → Microphone, bật quyền micro cho ứng dụng máy tính, rồi thử lại.";

/** Recordings taken off the list whose undo window is still open, also after leaving this screen. */
const leaving = new Set<number>();
/** The last deletion sent to Rust. */
let deleting: Promise<unknown> = Promise.resolve();
/** Reads the list again in the panel on screen, which may not be the one a Recording was deleted in. */
let refresh = () => {};

export function ShadowPanel({ line, waits, onPlayOriginal, onRecord }: { line: Line; waits: boolean; onPlayOriginal: () => void; onRecord: () => void }) {
  const toast = useToast();
  const [recs, setRecs] = useState<Recording[]>([]);
  /** The open microphone while recording. */
  const [mic, setMic] = useState<MediaStream | null>(null);
  const [silent, setSilent] = useState(false);
  const [err, setErr] = useState<string | null>(null);
  /** Ends the Recording being made, keeping it or not. */
  const finish = useRef<((keep: boolean) => void) | null>(null);
  const asking = useRef(false);
  const audio = useRef<{ id: number; el: HTMLAudioElement } | null>(null);
  /** The Line on screen; null once the panel is gone. */
  const here = useRef<number | null>(null);
  const asked = useRef(0);

  const load = useCallback(() => {
    const lineId = here.current;
    const turn = ++asked.current;
    if (lineId == null) return;
    const show = (all: Recording[]) => turn === asked.current && setRecs(all.filter((r) => !leaving.has(r.id)));
    api.recordings(lineId).then(show, () => show([]));
  }, []);

  // Leaving a Line ends its Recording, which is kept for that Line.
  useEffect(() => {
    here.current = line.id;
    refresh = load;
    setRecs([]);
    setErr(null);
    load();
    return () => {
      here.current = null;
      finish.current?.(true);
      audio.current?.el.pause();
    };
  }, [line.id, load]);

  const play = (r: Recording) => {
    audio.current?.el.pause();
    const el = new Audio(mediaUrl(r.path));
    audio.current = { id: r.id, el };
    el.play().catch(() => toast("Không phát được bản ghi này."));
  };

  // Off the list at once, deleted once it can no longer be taken back.
  const remove = (r: Recording) => {
    if (audio.current?.id === r.id) audio.current.el.pause();
    leaving.add(r.id);
    setRecs((all) => all.filter((x) => x.id !== r.id));
    const back = () => {
      leaving.delete(r.id);
      refresh();
    };
    toast("Đã xoá bản ghi", back, () => {
      deleting = api.deleteRecording(r.id).then(
        () => leaving.delete(r.id),
        (e) => {
          back();
          toast(errorText(e));
        },
      );
    });
  };

  const save = async (lineId: number, blob: Blob) => {
    try {
      // Rust keeps the newest three, so one being deleted must go first or it would push out another.
      // This message takes the place of the one that offers to undo.
      if (leaving.size) toast("Đã lưu bản ghi mới");
      await deleting;
      await api.saveRecording(lineId, Array.from(new Uint8Array(await blob.arrayBuffer())));
      if (here.current === lineId) load();
    } catch (e) {
      toast(errorText(e));
    }
  };

  const toggle = async () => {
    if (finish.current) return finish.current(true);
    if (asking.current) return;
    asking.current = true;
    // The microphone would hear them too.
    onRecord();
    audio.current?.el.pause();
    setErr(null);
    let stream: MediaStream | null = null;
    try {
      stream = await navigator.mediaDevices.getUserMedia({ audio: true });
      const open = stream;
      const close = () => open.getTracks().forEach((t) => t.stop());
      // The learner went on while Windows was asking about the microphone.
      if (here.current !== line.id) return close();
      const chunks: Blob[] = [];
      let keep = true;
      const r = new MediaRecorder(open, { mimeType: "audio/webm" });
      r.ondataavailable = (e) => chunks.push(e.data);
      // Also called when the microphone is unplugged.
      r.onstop = () => {
        close();
        finish.current = null;
        setMic(null);
        const blob = new Blob(chunks, { type: "audio/webm" });
        if (keep && blob.size) void save(line.id, blob);
      };
      r.start();
      finish.current = (k) => {
        if (r.state === "inactive") return;
        keep = k;
        r.stop();
      };
      setMic(open);
    } catch {
      stream?.getTracks().forEach((t) => t.stop());
      setErr(micDenied);
    } finally {
      asking.current = false;
    }
  };

  useShortcut("record", toggle);

  return (
    <section className="practice" aria-label="Shadowing">
      <div>
        <h2>Nói theo câu này</h2>
        <p className="muted">{waits ? "Bài tự dừng sau mỗi câu để tới lượt bạn." : "Nghe câu gốc, rồi nói theo."}</p>
      </div>
      <div className="lane">
        <b>Gốc</b>
        <button className="btn btn-quiet sm" type="button" aria-label="Nghe câu gốc" disabled={!!mic} onClick={onPlayOriginal}>
          <Icon name="play" />
          Nghe
        </button>
      </div>
      <div className="lane takes">
        <b>Bạn</b>
        {recs.length === 0 ? (
          <span className="muted small">Chưa có bản ghi cho câu này.</span>
        ) : (
          <ul aria-label="Bản ghi của bạn">
            {recs.map((r, i) => (
              <Take key={r.id} take={r} name={i ? `bản ghi trước ${i}` : "bản ghi mới nhất"} label={i ? `Trước ${i}` : "Mới nhất"} busy={!!mic} onPlay={() => play(r)} onRemove={() => remove(r)} />
            ))}
          </ul>
        )}
      </div>
      <div className="acts recorder">
        <button className={`btn btn-primary rec${mic ? " on" : ""}`} type="button" aria-pressed={!!mic} onClick={toggle}>
          <Icon name="mic" />
          {mic ? "Dừng ghi" : "Ghi âm"} <Key of="record" />
        </button>
        {mic && (
          <>
            <button className="btn btn-quiet" type="button" title="Bỏ bản đang thu, không lưu" onClick={() => finish.current?.(false)}>
              Huỷ
            </button>
            <LiveWave stream={mic} onSilent={setSilent} />
          </>
        )}
      </div>
      <p className="sr-only" role="status">
        {mic ? "Đang ghi âm" : ""}
      </p>
      {mic && silent && (
        <p className="muted small" role="status">
          Chưa nghe thấy tiếng, kiểm tra micro nhé.
        </p>
      )}
      {err && (
        <p className="field-err" role="alert">
          <Icon name="info" />
          <span>{err}</span>
        </p>
      )}
      {!inTauri && <p className="muted small">Bản xem thử trên trình duyệt không lưu bản ghi.</p>}
    </section>
  );
}

export function DictationPanel({ line, result, onChecked, onReplay }: { line: Line; result: Result | null; onChecked: (r: Result) => void; onReplay: () => void }) {
  const [typed, setTyped] = useState("");
  const [err, setErr] = useState<string | null>(null);
  const input = useRef<HTMLTextAreaElement>(null);
  useEffect(() => {
    setTyped("");
    setErr(null);
    input.current?.focus({ preventScroll: true });
  }, [line.id]);
  const check = () => api.dictation(line.id, typed).then(onChecked, (e) => setErr(errorText(e)));
  return (
    <section className="practice" aria-label="Luyện nghe">
      <div>
        <h2>Nghe rồi gõ lại</h2>
        <p className="muted">Gõ bằng kana, romaji hay kanji đều được, app chấm theo cách đọc.</p>
      </div>
      <form
        className="stack"
        onSubmit={(e) => {
          e.preventDefault();
          check();
        }}
      >
        <label className="stack-label">
          Bạn nghe được gì?
          <textarea
            ref={input}
            className="field"
            lang="ja"
            rows={2}
            value={typed}
            onChange={(e) => setTyped(e.target.value)}
            onKeyDown={(e) => {
              // Enter while an input method is choosing kanji belongs to the input method.
              if (e.key !== "Enter" || e.shiftKey || e.nativeEvent.isComposing) return;
              e.preventDefault();
              check();
            }}
          />
        </label>
        <div className="acts">
          <button className="btn btn-primary" type="submit">
            <Icon name="check" />
            {result ? "Chấm lại" : "Chấm câu này"}
          </button>
          <button className="btn btn-quiet" type="button" onClick={onReplay}>
            <Icon name="replay" />
            Nghe lại
          </button>
        </div>
      </form>
      {err && (
        <p className="field-err" role="alert">
          <Icon name="info" />
          <span>{err}</span>
        </p>
      )}
    </section>
  );
}

/** How the typed Line compares with the real one, in place of the plain Line. */
export function DictationResult({ result }: { result: Result }) {
  return (
    <div className="dictated" role="status">
      <p>
        <b>
          {result.correct}/{result.total}
        </b>{" "}
        <span className="muted">phần nghe đúng</span>
      </p>
      <p lang="ja" className="dictated-line">
        {result.chunks.map((c, i) => (
          <span key={i} className={c.ok ? undefined : "miss"} title={c.reading}>
            {c.surface}
            {!c.ok && <span className="sr-only"> (sai)</span>}
          </span>
        ))}
      </p>
    </div>
  );
}

/** How often the current Line plays before going on. */
export function LoopPanel({ times, round, onTimes }: { times: number; round: number; onTimes: (n: number) => void }) {
  return (
    <div className="loop">
      <b>Lặp câu này</b>
      <span className="stepper">
        <button className="icon-btn sm" type="button" aria-label="Bớt một lần" disabled={times <= 1} onClick={() => onTimes(times - 1)}>
          <Icon name="minus" />
        </button>
        <output className="num">{times} lần</output>
        <button className="icon-btn sm" type="button" aria-label="Thêm một lần" disabled={times >= 10} onClick={() => onTimes(times + 1)}>
          <Icon name="plus" />
        </button>
      </span>
      <span className="rounds" aria-hidden="true">
        {Array.from({ length: times }, (_, i) => (
          <i key={i} className={i < round ? "on" : undefined} />
        ))}
      </span>
      <span className="muted small">Đủ số lần sẽ tự sang câu sau</span>
    </div>
  );
}
