import { useCallback, useEffect, useRef, useState } from "react";
import { api, inTauri, mediaUrl } from "../api";
import { Icon } from "../Icons";
import type { Playback } from "../playback";
import type { Line, Source } from "../types";
import { useEpisodes } from "../episodes";
import { Cover } from "./Cover";
import { JobBar, useJob, useModelReady } from "./Jobs";
import { DownloadBar } from "./Episodes";
import { videoCtl, YouTubeFrame, ytErrorText } from "./YouTube";

/** The picture of a Source: its video, YouTube's own player, or what is in the way. */
export function Player({ src, playback, startMs, onCopy }: { src: Source; playback: Playback; startMs: number; onCopy: () => Promise<unknown> }) {
  return (
    <section className="player" aria-label={src.kind === "podcast" ? "Podcast" : "Video"}>
      {src.kind === "youtube" ? <YouTube src={src} playback={playback} startMs={startMs} /> : src.kind === "podcast" ? <EpisodeAudio src={src} playback={playback} startMs={startMs} /> : <LocalVideo src={src} playback={playback} startMs={startMs} onCopy={onCopy} />}
    </section>
  );
}

function LocalVideo({ src, playback, startMs, onCopy }: { src: Source; playback: Playback; startMs: number; onCopy: () => Promise<unknown> }) {
  const { attach, setPlaying, clock, toggle } = playback;
  const id = src.id;
  const [broken, setBroken] = useState(false);

  // A format the window cannot play (HEVC) is converted by itself, once per visit (ADR 0011).
  // `null` until the app has looked at the file.
  const [unplayable, setUnplayable] = useState<boolean | null>(null);
  // Only ffmpeg can tell; until it is downloaded the window just tries.
  const ffmpegReady = useModelReady("ffmpeg");
  const { job, start, cancel } = useJob("convert", id, () => {});
  const startNow = useRef(start);
  startNow.current = start;
  useEffect(() => {
    api.needsConversion(id).then(
      (need) => {
        setUnplayable(!!need);
        if (need) startNow.current();
      },
      () => setUnplayable(false),
    );
  }, [id, ffmpegReady]);
  const converting = useRef(false);
  useEffect(() => {
    // Finished, stopped or failed: play the copy if there is one now.
    if (converting.current && !job.running) {
      onCopy()
        .then(() => api.needsConversion(id))
        .then((need) => setUnplayable(!!need), () => {});
    }
    converting.current = job.running;
  }, [job.running, onCopy, id]);

  const latest = useRef({ playback, startMs });
  latest.current = { playback, startMs };
  const mount = useCallback((v: HTMLVideoElement | null) => attach(v && videoCtl(v)), [attach]);

  if (unplayable == null) return null;
  if (unplayable)
    return (
      <div className="in-the-way" role="status">
        <Icon name="film" className="ico big" />
        {job.running ? (
          <>
            <JobBar kind="convert" job={job} onCancel={cancel} />
            <p className="small">Chỉ phải chờ một lần. Trong lúc đó bạn vẫn đọc câu, tra từ và lưu từ được. File gốc giữ nguyên.</p>
          </>
        ) : (
          <>
            <p>{job.error ?? "Video này cần chuyển định dạng thì mới phát được."}</p>
            <button className="btn btn-primary sm" type="button" onClick={start}>
              Chuyển để xem
            </button>
          </>
        )}
      </div>
    );
  return (
    <>
      <video
        ref={mount}
        src={src.mediaPath ? mediaUrl(src.mediaPath) : undefined}
        poster={inTauri ? undefined : "/sample/kyoto.jpg"}
        preload="auto"
        onPlay={() => setPlaying(true)}
        onPause={() => setPlaying(false)}
        onLoadedMetadata={(e) => {
          e.currentTarget.currentTime = latest.current.startMs / 1000;
          clock.set(latest.current.startMs);
        }}
        onTimeUpdate={(e) => clock.set(e.currentTarget.currentTime * 1000)}
        onError={() => inTauri && setBroken(true)}
        onClick={toggle}
      />
      {broken && (
        <div className="in-the-way" role="alert">
          <Icon name="film" className="ico big" />
          <p>
            {ffmpegReady === false
              ? "Bộ xử lý video chưa tải xong. Tải xong app sẽ tự chuyển video này sang dạng phát được. Phụ đề và từ đã lưu vẫn dùng được."
              : "Không phát được video. File gốc có thể đã bị đổi chỗ hoặc xoá. Phụ đề và từ đã lưu vẫn dùng được."}
          </p>
        </div>
      )}
    </>
  );
}

/** An Episode: its picture, whole, and its sound. */
function EpisodeAudio({ src, playback, startMs }: { src: Source; playback: Playback; startMs: number }) {
  const { attach, setPlaying, clock, toggle } = playback;
  const { downloads, again } = useEpisodes();
  const [broken, setBroken] = useState(false);
  const start = useRef(startMs);
  start.current = startMs;
  const mount = useCallback((a: HTMLAudioElement | null) => attach(a && videoCtl(a)), [attach]);
  const download = downloads.find((d) => d.sourceId === src.id);
  const coming = !!download && !download.error;
  // New audio gets another chance.
  useEffect(() => {
    if (coming) return () => setBroken(false);
  }, [coming]);
  return (
    <>
      <div className="episode-art" onClick={src.audioMissing ? undefined : toggle}>
        {src.cover && <img className="behind" src={mediaUrl(src.cover)} alt="" />}
        <Cover item={src} className="square" />
      </div>
      {src.audioMissing || broken ? (
        <div className="in-the-way" role={download ? "status" : "alert"}>
          {coming ? (
            <DownloadBar download={download} />
          ) : (
            <>
              <p>{download?.error ?? (src.audioMissing ? "Âm thanh của tập này không còn trên máy." : "Không phát được âm thanh của tập này.")}</p>
              <button className="btn btn-primary sm" type="button" onClick={() => again(src)}>
                <Icon name="download" />
                Tải lại âm thanh
              </button>
            </>
          )}
          <p className="small">Phụ đề, bản dịch và từ đã lưu vẫn dùng được.</p>
        </div>
      ) : (
        <audio
          ref={mount}
          src={src.mediaPath ? mediaUrl(src.mediaPath) : undefined}
          preload="auto"
          onPlay={() => setPlaying(true)}
          onPause={() => setPlaying(false)}
          onLoadedMetadata={(e) => {
            e.currentTarget.currentTime = start.current / 1000;
            clock.set(start.current);
          }}
          onTimeUpdate={(e) => clock.set(e.currentTarget.currentTime * 1000)}
          onError={() => inTauri && setBroken(true)}
        />
      )}
    </>
  );
}

function YouTube({ src, playback, startMs }: { src: Source; playback: Playback; startMs: number }) {
  const { attach, setPlaying, clock, ctl } = playback;
  const [error, setError] = useState<number | "offline" | null>(null);
  // YouTube needs the network: losing it pauses the video and says so; Lines keep working.
  useEffect(() => {
    const off = () => {
      ctl.current?.pause();
      setError("offline");
    };
    const on = () => setError((e) => (e === "offline" ? null : e));
    window.addEventListener("offline", off);
    window.addEventListener("online", on);
    return () => {
      window.removeEventListener("offline", off);
      window.removeEventListener("online", on);
    };
  }, [ctl]);
  return (
    <>
      <YouTubeFrame
        videoId={src.mediaPath}
        onReady={(c) => {
          attach(c);
          c.seek(startMs);
          clock.set(startMs);
        }}
        onPlaying={setPlaying}
        onError={setError}
      />
      {error != null && (
        <div className="in-the-way" role="alert">
          <Icon name={error === "offline" ? "offline" : "yt"} className="ico big" />
          <p>{ytErrorText(error)}</p>
        </div>
      )}
    </>
  );
}

/** The original document in place of a video: the PDF itself, or the pasted text with the current Line marked. */
export function DocPane({ src, lines, cur, onPick }: { src: Source; lines: Line[]; cur: number; onPick: (i: number) => void }) {
  const page = lines[cur]?.page ?? 1;
  const text = useRef<HTMLElement>(null);
  useEffect(() => {
    text.current?.querySelector("mark")?.scrollIntoView({ block: "nearest" });
  }, [cur]);
  if (src.kind === "pdf")
    return (
      <section className="doc-pane" aria-label="Trang PDF gốc">
        {inTauri ? <iframe title={src.title} src={`${mediaUrl(src.mediaPath)}#page=${page}`} /> : <p className="muted">Trang PDF {page} hiện ở đây khi chạy trong app.</p>}
      </section>
    );
  return (
    <article className="doc-pane doc-text" lang="ja" ref={text} aria-label="Văn bản gốc">
      {lines.map((l, i) =>
        i === cur ? (
          <mark key={l.id}>{l.ja}</mark>
        ) : (
          <span key={l.id} onClick={() => onPick(i)}>
            {l.ja}
          </span>
        ),
      )}
    </article>
  );
}
