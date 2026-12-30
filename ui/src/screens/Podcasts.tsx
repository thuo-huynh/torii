import { useCallback, useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import { api, errorText, onEvent } from "../api";
import { EpisodeRow, PodcastArt } from "../components/Episodes";
import { Empty, Failed, Loading } from "../components/State";
import { isChannel, NO_SEARCH, useEpisodes, WAITING, type Answer } from "../episodes";
import { Icon } from "../Icons";
import { matches } from "../text";
import type { Podcast, Podcasts as Saved } from "../types";
import { go, href, RELOAD_EVENT, useToast } from "../ui";

const to = (feed: string) => href({ name: "podcasts", feed });

/** The address in what was typed; null when it is a name. */
export function feedAddress(typed: string): string | null {
  const text = typed.trim();
  if (/^[a-z]+:\/\//i.test(text)) return text;
  return /^[\w-]+(\.[\w-]+)+\/\S*$/.test(text) ? `https://${text}` : null;
}

/** Runs `again` after a download, a deletion or a reading in the background. */
function useChanges(again: () => void) {
  useEffect(() => {
    window.addEventListener(RELOAD_EVENT, again);
    const off = onEvent("podcasts-changed", again);
    return () => {
      window.removeEventListener(RELOAD_EVENT, again);
      off();
    };
  }, [again]);
}

/** Without `feed`: the Podcasts the learner follows and a way to find others. */
export function Podcasts({ feed }: { feed?: string }) {
  return feed ? <Show feed={feed} /> : <All />;
}

function Find() {
  const { search, setSearch } = useEpisodes();
  const { typed, asked } = search;
  const submit = () => {
    const name = typed.trim();
    if (!name) return;
    const link = feedAddress(name);
    if (link) return go({ name: "podcasts", feed: link });
    setSearch((s) => ({ ...s, asked: name }));
    ask("podcasts", name);
    ask("channels", name);
  };
  /** Each directory answers, or fails, on its own. */
  const ask = (where: "podcasts" | "channels", name: string) => {
    // An answer to an older question must not replace this one.
    const answer = (a: Answer) => setSearch((s) => (s.asked === name ? { ...s, [where]: a } : s));
    answer(WAITING);
    (where === "podcasts" ? api.searchPodcasts : api.searchChannels)(name).then(
      (found) => answer({ found, error: null }),
      (e) => answer({ found: null, error: errorText(e) }),
    );
  };
  return (
    <>
      <form
        className="add-row"
        role="search"
        noValidate
        onSubmit={(e) => {
          e.preventDefault();
          submit();
        }}
      >
        <div className="add-link">
          <Icon name={feedAddress(typed) ? "link" : "search"} />
          <input
            type="search"
            aria-label="Tên podcast hoặc link"
            placeholder="Tìm podcast theo tên, hoặc dán link RSS, link kênh YouTube"
            autoComplete="off"
            value={typed}
            onChange={(e) => {
              const text = e.target.value;
              setSearch((s) => (text ? { ...s, typed: text } : NO_SEARCH));
            }}
          />
          <button className="btn btn-ink sm" type="submit" disabled={!typed.trim()}>
            {feedAddress(typed) ? "Mở" : "Tìm"}
          </button>
        </div>
      </form>
      {asked && (
        <section aria-label="Kết quả tìm podcast">
          <div className="head">
            <h2>Kết quả cho “{asked}”</h2>
          </div>
          <Results title="Podcast" {...search.podcasts} again={() => ask("podcasts", asked)}>
            Không có podcast nào tên như vậy. Thử tên khác, thử tên viết bằng tiếng Nhật, hoặc dán link RSS.
          </Results>
          <Results title="Kênh YouTube" {...search.channels} again={() => ask("channels", asked)}>
            Không có kênh nào tên như vậy. Thử tên khác, hoặc dán link kênh.
          </Results>
        </section>
      )}
    </>
  );
}

/** One row; with more, the other directory would be out of sight. */
const AT_FIRST = 5;

/** What one directory found. `children` is what to do when it found nothing. */
function Results({ title, found, error, again, children }: Answer & { title: string; again: () => void; children: ReactNode }) {
  const [all, setAll] = useState(false);
  useEffect(() => setAll(false), [found]);
  return (
    <section className="found" aria-label={title}>
      <h3>{title}</h3>
      {error ? (
        <Failed error={error} next={<button className="btn btn-quiet" type="button" onClick={again}>Thử lại</button>} />
      ) : !found ? (
        <Loading>Đang tìm</Loading>
      ) : found.length === 0 ? (
        <p className="muted">{children}</p>
      ) : (
        <>
          <ul className="shows">
            {(all ? found : found.slice(0, AT_FIRST)).map((f) => (
              <Card key={f.feed} {...f} more={f.author} />
            ))}
          </ul>
          {!all && found.length > AT_FIRST && (
            <button className="btn btn-quiet sm" type="button" onClick={() => setAll(true)}>
              Xem thêm {found.length - AT_FIRST} kết quả
            </button>
          )}
        </>
      )}
    </section>
  );
}

function Card({ feed, title, art, more, news = 0 }: { feed: string; title: string; art: string | null; more: string; news?: number }) {
  return (
    <li>
      <a className="show" href={to(feed)}>
        <PodcastArt art={art} />
        <b lang="ja">{title}</b>
        <span className="muted small">{more}</span>
        {isChannel(feed) && <span className="on-youtube">YouTube</span>}
        {news > 0 && <span className="new-mark">{news} tập mới</span>}
      </a>
    </li>
  );
}

function All() {
  const toast = useToast();
  const { downloads, study } = useEpisodes();
  const [data, setData] = useState<Saved | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [reading, setReading] = useState(false);
  const load = useCallback(() => {
    api.podcasts().then(
      (d) => {
        setData(d);
        setError(null);
      },
      (e) => setError(errorText(e)),
    );
  }, []);
  useEffect(load, [load]);
  useChanges(load);

  const refresh = async () => {
    setReading(true);
    try {
      const failed = await api.refreshPodcasts();
      if (failed) toast(`Không đọc được ${failed} podcast. Danh sách cũ vẫn còn.`);
      load();
    } catch (e) {
      toast(errorText(e));
    } finally {
      setReading(false);
    }
  };
  const seen = async () => {
    try {
      await api.episodesSeen(null);
      load();
    } catch (e) {
      toast(errorText(e));
    }
  };
  const starters = data?.starters.filter((s) => !data.followed.some((f) => f.feed === s.feed)) ?? [];
  return (
    <main className="page">
      <h1>Podcast</h1>
      <Find />
      {error && !data ? (
        <Failed error={error} next={<button className="btn btn-quiet" type="button" onClick={load}>Thử lại</button>} />
      ) : !data ? (
        <Loading>Đang mở podcast</Loading>
      ) : (
        <>
          {data.newEpisodes.length > 0 && (
            <section aria-label="Tập mới">
              <div className="head">
                <h2>Tập mới</h2>
                <button className="btn btn-quiet sm end" type="button" onClick={seen}>
                  Đánh dấu đã xem
                </button>
              </div>
              <ul className="episodes">
                {data.newEpisodes.map((e) => (
                  <EpisodeRow key={e.key} feed={e.feed} episode={e} from={e.podcast} art={e.art} download={downloads.find((d) => d.key === e.key)} onStudy={study} />
                ))}
              </ul>
            </section>
          )}
          <section aria-label="Đang theo dõi">
            <div className="head">
              <h2>Đang theo dõi</h2>
              {data.followed.length > 0 && (
                <button className="btn btn-quiet sm end" type="button" onClick={refresh} disabled={reading}>
                  <Icon name="replay" />
                  {reading ? "Đang đọc" : "Làm mới"}
                </button>
              )}
            </div>
            {data.followed.length > 0 ? (
              <ul className="shows">
                {data.followed.map((f) => (
                  <Card key={f.feed} {...f} more={f.author} news={f.newCount} />
                ))}
              </ul>
            ) : (
              <Empty icon="podcast" title="Chưa theo dõi podcast nào">
                Tìm một podcast tiếng Nhật ở trên rồi bấm Theo dõi. Tập mới sẽ hiện ở đây.
              </Empty>
            )}
          </section>
          {starters.length > 0 && (
            <section aria-label="Gợi ý để bắt đầu">
              <div className="head">
                <h2>Gợi ý để bắt đầu</h2>
              </div>
              <ul className="shows">
                {starters.map((s) => (
                  <Card key={s.feed} {...s} more={s.why} />
                ))}
              </ul>
            </section>
          )}
        </>
      )}
    </main>
  );
}

const readTime = (iso: string) => new Date(iso).toLocaleString("vi-VN", { hour: "2-digit", minute: "2-digit", day: "2-digit", month: "2-digit", year: "numeric" });

function Show({ feed }: { feed: string }) {
  const toast = useToast();
  const { downloads, study } = useEpisodes();
  const [show, setShow] = useState<Podcast | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [reading, setReading] = useState<"new" | "older" | null>("new");
  const [query, setQuery] = useState("");
  /** New when this screen opened: they stay marked here after they count as seen. */
  const news = useRef(new Set<string>());
  const alive = useRef(true);
  useEffect(() => {
    alive.current = true;
    return () => void (alive.current = false);
  }, []);
  const put = useCallback((p: Podcast) => {
    const unseen = p.episodes.filter((e) => e.isNew);
    unseen.forEach((e) => news.current.add(e.key));
    setShow({ ...p, episodes: p.episodes.map((e) => (news.current.has(e.key) ? { ...e, isNew: true } : e)) });
    if (unseen.length) api.episodesSeen(p.feed).catch(() => {});
  }, []);

  const read = useCallback(async (older = false) => {
    setReading(older ? "older" : "new");
    setError(null);
    try {
      const p = await api.readPodcast(feed, older);
      // The link had the channel's name in it; its id is what Torii knows it by.
      if (isChannel(p.feed) && p.feed !== feed) {
        if (alive.current) location.replace(to(p.feed));
        return;
      }
      put(p);
    } catch (e) {
      setError(errorText(e));
    } finally {
      setReading(null);
    }
  }, [feed, put]);
  // What Torii has of it is there at once; its server may take long.
  useEffect(() => {
    let here = true;
    api
      .podcast(feed)
      .then((p) => here && p && put(p), () => {})
      .then(() => {
        if (here) void read();
      });
    return () => {
      here = false;
    };
  }, [feed, put, read]);
  const again = useCallback(() => {
    api.podcast(feed).then((p) => p && put(p), () => {});
  }, [feed, put]);
  useChanges(again);

  const follow = async () => {
    if (!show) return;
    try {
      await (show.followed ? api.unfollowPodcast : api.followPodcast)(show.feed);
      toast(show.followed ? `Đã bỏ theo dõi ${show.title}. Các tập đã học vẫn ở trong thư viện.` : `Đang theo dõi ${show.title}. Tập mới sẽ hiện ở trang Podcast.`);
      again();
    } catch (e) {
      toast(errorText(e));
    }
  };
  const found = useMemo(() => show?.episodes.filter((e) => matches(query, e.title)) ?? [], [show, query]);
  const byKey = useMemo(() => new Map(downloads.map((d) => [d.key, d])), [downloads]);

  if (!show)
    return (
      <main className="page">
        {error ? (
          <Failed
            error={error}
            next={
              <>
                <button className="btn btn-primary" type="button" onClick={() => read()}>
                  Thử lại
                </button>
                <a className="btn btn-quiet" href={href({ name: "podcasts" })}>
                  Tìm podcast khác
                </a>
              </>
            }
          />
        ) : (
          <Loading>Đang đọc podcast</Loading>
        )}
      </main>
    );
  return (
    <main className="page">
      <header className="show-head">
        <PodcastArt art={show.art} />
        <div className="show-what">
          <h1 lang="ja">{show.title}</h1>
          {show.author && (
            <p className="muted" lang="ja">
              {show.author} {isChannel(show.feed) && <span className="on-youtube">YouTube</span>}
            </p>
          )}
          <p className="show-about" lang="ja" tabIndex={0}>
            {show.about}
          </p>
          <div className="acts">
            <button className={`btn ${show.followed ? "btn-quiet" : "btn-primary"}`} type="button" onClick={follow}>
              {!show.followed && <Icon name="plus" />}
              {show.followed ? "Bỏ theo dõi" : "Theo dõi"}
            </button>
            <button className="btn btn-quiet" type="button" onClick={() => read()} disabled={!!reading}>
              <Icon name="replay" />
              {reading === "new" ? "Đang đọc" : "Làm mới"}
            </button>
          </div>
          {show.readAt && <p className="muted small">Đọc lần cuối lúc {readTime(show.readAt)}</p>}
        </div>
      </header>
      {error && (
        <p className="field-err" role="alert">
          <Icon name="warn" />
          <span>{error} Bên dưới là danh sách của lần đọc trước.</span>
        </p>
      )}
      <section aria-label="Các tập">
        <div className="filters">
          <h2>{show.more ? `${show.episodes.length.toLocaleString("vi-VN")} tập mới nhất` : `${show.episodes.length.toLocaleString("vi-VN")} tập`}</h2>
          <label className="find">
            <Icon name="search" />
            <input type="search" aria-label="Lọc tập theo tên" placeholder="Lọc theo tên" value={query} onChange={(e) => setQuery(e.target.value)} />
          </label>
        </div>
        {found.length > 0 ? (
          <ul className="episodes" aria-label="Các tập">
            {found.map((e) => (
              <EpisodeRow key={e.key} feed={show.feed} episode={e} download={byKey.get(e.key)} onStudy={study} />
            ))}
          </ul>
        ) : (
          <Empty icon="search" title={query ? "Không có tập nào khớp" : "Podcast này chưa có tập nào"}>
            {query ? "Thử tên khác." : undefined}
          </Empty>
        )}
        {show.more && (
          <div className="older">
            <button className="btn btn-quiet" type="button" onClick={() => read(true)} disabled={!!reading}>
              {reading === "older" ? "Đang tải thêm" : "Tải thêm tập cũ"}
            </button>
            {query && <span className="muted small">Mới lọc trong {show.episodes.length.toLocaleString("vi-VN")} tập đã tải.</span>}
          </div>
        )}
      </section>
    </main>
  );
}
