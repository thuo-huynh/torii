// Episodes on their way into the library. The downloads run in Rust one after another, so they
// go on while the learner is on another screen; this follows them for the whole app.
import { createContext, useCallback, useContext, useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import { api, errorText, onEvent } from "./api";
import { untilReady } from "./components/Jobs";
import type { Downloading, Episode, FoundPodcast, Source } from "./types";
import { go, RELOAD_EVENT, useToast } from "./ui";

/** One that failed stays, with the reason, until it is tried again. */
export type Download = Downloading & {
  error?: string;
  /** The Part it needs is still downloading itself. */
  waiting?: boolean;
  /** A video of a YouTube channel: nothing is downloaded, only its captions are looked for. */
  youtube?: boolean;
};

/** What one directory answered. */
export interface Answer {
  found: FoundPodcast[] | null;
  error: string | null;
}
export const WAITING: Answer = { found: null, error: null };

/** The last search for a Podcast: still there after opening one and coming back. */
export interface Search {
  typed: string;
  /** What was searched for; empty when nothing was. */
  asked: string;
  podcasts: Answer;
  channels: Answer;
}
export const NO_SEARCH: Search = { typed: "", asked: "", podcasts: WAITING, channels: WAITING };

/** Whether a Podcast is a YouTube channel. Its Episodes are ordinary YouTube Sources. */
export const isChannel = (feed: string) => feed.startsWith("https://www.youtube.com/channel/");

interface Ctx {
  downloads: Download[];
  /** Opens the Episode, once it is on this computer. */
  study: (feed: string, e: Episode) => void;
  /** Gets the audio of a Source back. */
  again: (src: Source) => void;
  stop: (d: Download) => void;
  /** Sources whose audio came back with another length. */
  shifted: Set<number>;
  forgetShift: (sourceId: number) => void;
  search: Search;
  setSearch: (f: (s: Search) => Search) => void;
}
const EpisodesCtx = createContext<Ctx | null>(null);
export const useEpisodes = () => useContext(EpisodesCtx)!;

/** `onPodcasts`: the learner is on the Podcast screen and waits for what they asked for. */
export function EpisodesProvider({ onPodcasts, children }: { onPodcasts: boolean; children: ReactNode }) {
  const toast = useToast();
  const [downloads, setDownloads] = useState<Download[]>([]);
  const [shifted, setShifted] = useState(new Set<number>());
  const [search, setSearch] = useState(NO_SEARCH);
  const here = useRef(onPodcasts);
  here.current = onPodcasts;
  const waits = useRef(new Map<string, AbortController>());

  const put = useCallback((d: Download) => {
    const same = (x: Download) => x.key === d.key || (d.sourceId != null && x.sourceId === d.sourceId);
    setDownloads((all) => (all.some(same) ? all.map((x) => (same(x) ? d : x)) : [...all, d]));
  }, []);
  const drop = useCallback((key: string) => setDownloads((all) => all.filter((d) => d.key !== key)), []);

  useEffect(() => {
    api.episodeDownloads().then((all) => all.forEach(put), () => {});
    const offProgress = onEvent<Downloading>("episode-progress", put);
    const offDone = onEvent<{ key: string; title: string; sourceId: number | null; shifted: boolean; error: string | null }>("episode-done", (d) => {
      if (d.error) {
        const error = d.error;
        setDownloads((all) => all.map((x) => (x.key === d.key ? { ...x, running: false, error } : x)));
        if (!here.current) toast(`${d.title}: ${error}`);
        return;
      }
      drop(d.key);
      const id = d.sourceId;
      // Stopped by the learner.
      if (id == null) return;
      if (d.shifted) setShifted((all) => new Set(all).add(id));
      // The Study screen, if it is open on this Source, takes the audio.
      window.dispatchEvent(new Event(RELOAD_EVENT));
      const open = () => go({ name: "study", id });
      if (here.current) open();
      else if (!location.hash.startsWith(`#/study/${id}`)) toast(`Đã tải xong ${d.title}`, open, undefined, "Mở");
    });
    return () => {
      offProgress();
      offDone();
    };
  }, [put, drop, toast]);

  const ask = useCallback(
    async (d: Download, start: () => Promise<number | null | void>) => {
      put(d);
      try {
        const giveUp = new AbortController();
        waits.current.set(d.key, giveUp);
        const part = d.youtube ? "ytdlp" : "ffmpeg";
        const state = (await api.models()).find((m) => m.id === part)?.state ?? "ready";
        if (state !== "ready") {
          put({ ...d, waiting: true });
          // Ahead of the queue, unless the learner paused it.
          if ((await api.modelAuto()).state === "downloading") await api.modelDownload(part);
          await untilReady(part, giveUp.signal);
        }
        if (giveUp.signal.aborted) return;
        put(d);
        const id = await start();
        if (typeof id !== "number") return;
        drop(d.key);
        const open = () => go({ name: "study", id });
        if (here.current) open();
        else toast(`Đã mở xong ${d.title}`, open, undefined, "Mở");
      } catch (e) {
        put({ ...d, error: errorText(e) });
      }
    },
    [put, drop, toast],
  );
  const study = useCallback((feed: string, e: Episode) => {
    const d = { key: e.key, title: e.title, sourceId: null, running: false, done: 0, total: 0 };
    if (isChannel(feed)) void ask({ ...d, youtube: true }, () => api.addYoutube(`https://www.youtube.com/watch?v=${e.key}`));
    else void ask(d, () => api.studyEpisode(feed, e.key));
  }, [ask]);
  const again = useCallback(
    // Rust knows the Episode by its key; here only the Source is known until the first event.
    (src: Source) => void ask({ key: `source-${src.id}`, title: src.title, sourceId: src.id, running: false, done: 0, total: 0 }, () => api.episodeAudioAgain(src.id).then(() => null)),
    [ask],
  );
  const stop = useCallback(({ key }: Download) => {
    waits.current.get(key)?.abort();
    drop(key);
    api.stopEpisode(key).catch(() => {});
  }, [drop]);
  const forgetShift = useCallback((id: number) => setShifted((all) => new Set([...all].filter((x) => x !== id))), []);

  const value = useMemo(() => ({ downloads, study, again, stop, shifted, forgetShift, search, setSearch }), [downloads, study, again, stop, shifted, forgetShift, search]);
  return <EpisodesCtx.Provider value={value}>{children}</EpisodesCtx.Provider>;
}
