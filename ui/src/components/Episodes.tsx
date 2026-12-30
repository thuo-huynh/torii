// Pieces of the Podcast screens: a picture from a feed, one Episode, its download.
import { memo, useEffect, useState } from "react";
import { api, errorText, mediaUrl } from "../api";
import { isChannel, useEpisodes, type Download } from "../episodes";
import { Icon } from "../Icons";
import { fmtTime, formatBytes } from "../lib";
import type { Episode } from "../types";
import { href } from "../ui";
import { ModelOffer } from "./Jobs";

/** Asked once each: the same picture stands in several lists. */
const files = new Map<string, Promise<string>>();
const fileOf = (address: string) => {
  let file = files.get(address);
  if (!file) {
    file = api.podcastArt(address);
    files.set(address, file);
    // Without a network now; the next screen may have one.
    file.catch(() => files.delete(address));
  }
  return file;
};

export function PodcastArt({ art, className = "" }: { art: string | null; className?: string }) {
  const [file, setFile] = useState<string | null>(null);
  useEffect(() => {
    let here = true;
    setFile(null);
    if (art) fileOf(art).then((f) => here && setFile(f), () => {});
    return () => {
      here = false;
    };
  }, [art]);
  return (
    <span className={`cover square ${className}`} aria-hidden="true">
      {file ? <img src={mediaUrl(file)} alt="" onError={() => setFile(null)} /> : <Icon name="podcast" className="ico big" />}
    </span>
  );
}

export function DownloadBar({ download: d }: { download: Download }) {
  const { stop } = useEpisodes();
  const pct = d.total ? Math.min(100, Math.floor((d.done / d.total) * 100)) : 0;
  // All of it is here and ffmpeg makes it ready to play.
  if (d.youtube && !d.waiting)
    return (
      <div className="job-bar" role="status">
        <span className="small">Đang lấy phụ đề từ YouTube, có thể mất vài chục giây</span>
      </div>
    );
  const text = d.waiting
    ? d.youtube
      ? "Đang chờ phần lấy phụ đề YouTube tải xong rồi tự mở tập này"
      : "Đang chờ bộ xử lý âm thanh tải xong rồi tự tải tập này"
    : !d.running
      ? "Đang chờ tới lượt tải"
      : d.total && d.done >= d.total
        ? "Đang chuẩn bị âm thanh"
        : d.total
          ? `Đang tải ${formatBytes(d.done)} / ${formatBytes(d.total)}`
          : `Đang tải ${formatBytes(d.done)}`;
  return (
    <>
      <div className="job-bar">
        <div className="job-text">
          <span className="small">{text}</span>
          <span className="meter" role="progressbar" aria-label={`Tải ${d.title}`} aria-valuenow={pct} aria-valuemin={0} aria-valuemax={100}>
            <span style={{ width: `${pct}%` }} />
          </span>
        </div>
        <button className="btn btn-quiet sm" type="button" aria-label={`Dừng tải ${d.title}`} onClick={() => stop(d)}>
          Dừng
        </button>
      </div>
      {d.waiting && (d.youtube ? <ModelOffer id="ytdlp" what="phần lấy phụ đề YouTube" /> : <ModelOffer id="ffmpeg" what="bộ xử lý âm thanh" />)}
    </>
  );
}

const day = (iso: string) => new Date(iso).toLocaleDateString("vi-VN", { day: "2-digit", month: "2-digit", year: "numeric" });

/** One Episode as a row. `from` is the name of its Podcast, where the list has several. */
export const EpisodeRow = memo(function EpisodeRow({ feed, episode: e, from, art, download, onStudy }: { feed: string; episode: Episode; from?: string; art?: string | null; download?: Download; onStudy: (feed: string, e: Episode) => void }) {
  const [notes, setNotes] = useState<{ text: string } | { error: string } | null>(null);
  const [open, setOpen] = useState(false);
  const show = () => {
    setOpen(!open);
    if (open || (notes && "text" in notes)) return;
    setNotes(null);
    api.episodeNotes(feed, e.key).then(
      (text) => setNotes({ text }),
      (error) => setNotes({ error: errorText(error) }),
    );
  };
  const running = download && !download.error;
  return (
    <li className="episode">
      {art !== undefined && <PodcastArt art={art} className="small-art" />}
      <div className="episode-what">
        <b lang="ja">{e.title}</b>
        <span className="muted small">
          {e.isNew && <span className="new-mark">Mới</span>}
          {[from, e.publishedAt && day(e.publishedAt), e.durationMs && fmtTime(e.durationMs)].filter(Boolean).join(" · ")}
          {e.hasTranscript && <span className="has-text">Có lời thoại</span>}
        </span>
      </div>
      <div className="acts">
        {/* YouTube does not say it in a channel's list. */}
        {!isChannel(feed) && (
          <button className="btn btn-quiet sm" type="button" aria-expanded={open} aria-label={`Giới thiệu tập ${e.title}`} onClick={show}>
            Giới thiệu
          </button>
        )}
        {e.sourceId != null ? (
          <a className="btn btn-quiet sm" href={href({ name: "study", id: e.sourceId })} aria-label={`Mở ${e.title}`}>
            Mở
          </a>
        ) : !e.hasAudio ? (
          <span className="muted small only-video">Chỉ có video</span>
        ) : (
          !running && (
            <button className="btn btn-primary sm" type="button" aria-label={`${download ? "Thử lại" : "Học"} ${e.title}`} onClick={() => onStudy(feed, e)}>
              {download ? "Thử lại" : "Học"}
            </button>
          )
        )}
      </div>
      {running && <DownloadBar download={download} />}
      {download?.error && (
        <p className="field-err" role="alert">
          <Icon name="warn" />
          <span>{download.error}</span>
        </p>
      )}
      {open && (
        <p className="episode-notes" lang="ja">
          {!notes ? "Đang mở…" : "error" in notes ? notes.error : notes.text || "Tập này không có phần giới thiệu."}
        </p>
      )}
    </li>
  );
});
