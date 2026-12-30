import { useCallback, useEffect, useRef, useState, type ReactNode } from "react";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { api, errorText, inTauri, onEvent } from "./api";
import { Icon, IconSprite, type IconName } from "./Icons";
import { AutoDownloadBar } from "./components/Models";
import { ModelOffer, untilReady } from "./components/Jobs";
import { importPlan, linkNames } from "./lib";
import { LibraryProvider, percent, useLibrary } from "./library";
import { SettingsProvider, useSettings } from "./settings";
import { Key, ShortcutListener, shown, useKeymap, useShortcut } from "./shortcuts";
import { chooseFiles } from "./components/AddSource";
import { type Command, QuickFind } from "./components/QuickFind";
import { Logo } from "./components/Logo";
import { WindowBar } from "./components/WindowBar";
import { Backdrop } from "./components/Backdrop";
import { go, href, RELOAD_EVENT, ToastProvider, useRoute, useToast, type Route } from "./ui";
import { EpisodesProvider } from "./episodes";
import { Home } from "./screens/Home";
import { Podcasts } from "./screens/Podcasts";
import { LibraryScreen } from "./screens/Library";
import { ListScreen } from "./screens/Lists";
import { Study } from "./screens/Study";
import { Review } from "./screens/Review";
import { ThemeEditor } from "./screens/ThemeEditor";
import { Words } from "./screens/Words";
import { hush } from "./voice";
import { SettingsScreen } from "./screens/Settings";
import type { PartId } from "./types";

/** What opening something needs, and how the learner is told that it is still downloading. */
const NEEDS: Partial<Record<PartId, string>> = { ffmpeg: "bộ xử lý video", pdf: "bộ đọc PDF", ytdlp: "phần lấy phụ đề YouTube" };

const PLAYLIST = "playlist YouTube";

export type Importer = {
  busy: string | null;
  /** The Part a Source waits for; it opens by itself once that is downloaded. */
  waiting: PartId | null;
  stopWaiting: () => void;
  error: string | null;
  open: (paths: string[]) => void;
  /** A video or a playlist. A video opened from a Study list keeps going in that list. */
  openYoutube: (link: string, list?: number) => Promise<boolean>;
  /** The link of a video just opened that names a playlist too. */
  offered: string | null;
  openPlaylist: (link: string) => Promise<boolean>;
  refuseOffer: () => void;
  openText: (title: string, text: string) => Promise<string | null>;
  clearError: () => void;
};

function useImporter(studying: number | null): Importer {
  const [busy, setBusy] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const clearError = useCallback(() => setError(null), []);
  const [waiting, setWaiting] = useState<PartId | null>(null);
  const wait = useRef<AbortController | null>(null);
  const stopWaiting = useCallback(() => wait.current?.abort(), []);
  const toast = useToast();
  const available = useCallback(async (need: PartId) => {
    wait.current?.abort();
    const giveUp = (wait.current = new AbortController());
    const ready = untilReady(need, giveUp.signal);
    const now = await api.models();
    if ((now.find((m) => m.id === need)?.state ?? "ready") === "ready") return true;
    setWaiting(need);
    try {
      // Ahead of the queue, unless the learner paused it.
      if ((await api.modelAuto()).state === "downloading") await api.modelDownload(need);
      return await ready;
    } finally {
      setWaiting(null);
    }
  }, []);
  const run = useCallback(async (label: string, work: () => Promise<Route | void>, need?: PartId) => {
    setError(null);
    setBusy(label);
    try {
      if (need && !(await available(need))) return false;
      const route = await work();
      if (route) go(route);
      return true;
    } catch (e) {
      setError(errorText(e));
      return false;
    } finally {
      setBusy(null);
    }
  }, [available]);
  const open = useCallback(
    async (paths: string[]) => {
      const plan = importPlan(paths, studying);
      const name = (p: string) => p.split(/[\\/]/).pop() ?? p;
      if (plan.kind === "none") {
        setError("File này không mở được. Chọn video (.mp4, .mkv, .webm, .mov) kèm phụ đề (.srt, .ass, .vtt), hoặc một file PDF.");
      } else if (plan.kind === "video") {
        await run(name(plan.files[0]), async () => ({ name: "study", id: await api.importFiles(plan.files) }), "ffmpeg");
      } else if (plan.kind === "pdf") {
        await run(name(plan.path), async () => ({ name: "study", id: await api.importPdf(plan.path) }), "pdf");
      } else {
        const ok = await run("phụ đề", () => api.attachSubtitles(plan.sourceId, plan.files));
        if (ok) {
          window.dispatchEvent(new Event(RELOAD_EVENT));
          toast("Đã thêm phụ đề");
        }
      }
    },
    [studying, run, toast],
  );
  const [offered, setOffered] = useState<string | null>(null);
  const refuseOffer = useCallback(() => setOffered(null), []);
  const openPlaylist = useCallback(
    (link: string) => {
      setOffered(null);
      return run(
        PLAYLIST,
        async () => {
          const { listId, cutFrom } = await api.addPlaylist(link);
          if (cutFrom) toast(`Playlist có ${cutFrom} video, Torii lấy 500 video đầu`);
          return { name: "lists", id: listId };
        },
        "ytdlp",
      );
    },
    [run, toast],
  );
  const openYoutube = useCallback(
    async (link: string, list?: number) => {
      const names = linkNames(link);
      if (names === "playlist") return openPlaylist(link);
      setOffered(null);
      const opened = await run("video YouTube", async () => ({ name: "study", id: await api.addYoutube(link), list }), "ytdlp");
      if (opened && names === "both") setOffered(link);
      return opened;
    },
    [run, openPlaylist],
  );
  const openText = useCallback(async (title: string, text: string) => {
    try {
      go({ name: "study", id: await api.addText(title, text) });
      return null;
    } catch (e) {
      return errorText(e);
    }
  }, []);
  return { busy, waiting, stopWaiting, error, open, openYoutube, offered, openPlaylist, refuseOffer, openText, clearError };
}

function Sidebar({ at, open, onToggle }: { at: Route["name"]; open: boolean; onToggle: () => void }) {
  const { home } = useLibrary();
  const due = home?.dueCount ?? 0;
  const key = shown(useKeymap().sidebar).join("+");
  const link = (route: Route, icon: IconName, text: string, badge?: ReactNode) => (
    <a className="nav" href={href(route)} aria-current={at === route.name ? "page" : undefined} title={open ? undefined : text}>
      <Icon name={icon} />
      <span className="nav-text">{text}</span>
      {badge}
    </a>
  );
  const toggle = open ? "Thu gọn thanh bên" : "Mở rộng thanh bên";
  return (
    <nav className="sidebar" aria-label="Điều hướng chính">
      {link({ name: "home" }, "home", "Trang chủ")}
      {link({ name: "library" }, "shelf", "Thư viện")}
      {link({ name: "podcasts" }, "podcast", "Podcast")}
      {link({ name: "words" }, "bookmark", "Từ đã lưu")}
      {link(
        { name: "review" },
        "review",
        "Ôn tập",
        due > 0 && (
          <span className="due num">
            <span aria-hidden="true">{due > 99 ? "99+" : due}</span>
            <span className="sr-only">{due} thẻ đến hạn</span>
          </span>
        ),
      )}
      {open && home && home.library.length > 0 && (
        <div className="recent">
          <h2 className="cap">Mở gần đây</h2>
          <ul>
            {home.library.slice(0, 5).map((l) => (
              <li key={l.id}>
                <a href={href({ name: "study", id: l.id })}>
                  <span lang="ja">{l.title}</span>
                  <span className="num">{l.lastStudiedAt ? `${percent(l)}%` : "Mới"}</span>
                </a>
              </li>
            ))}
          </ul>
        </div>
      )}
      <span className="grow" />
      <div className="sidebar-foot">
        {link({ name: "settings", tab: "look" }, "gear", "Cài đặt")}
        <button className="icon-btn" type="button" aria-label={toggle} title={`${toggle} (${key})`} aria-expanded={open} onClick={onToggle}>
          <Icon name="panel" />
        </button>
      </div>
    </nav>
  );
}

function Topbar({ onFind }: { onFind: () => void }) {
  return (
    <header className="frame-bar" data-tauri-drag-region="deep">
      <a className="brand" href={href({ name: "home" })}>
        <Logo />
        Torii
      </a>
      <button className="icon-btn sm" type="button" aria-label="Quay lại" title="Quay lại" onClick={() => history.back()}>
        <Icon name="back" />
      </button>
      <button className="icon-btn sm" type="button" aria-label="Đi tới" title="Đi tới" onClick={() => history.forward()}>
        <Icon name="next" />
      </button>
      <span className="grow" />
      {!inTauri && (
        <span className="sample-tag" title="Chạy trên trình duyệt với dữ liệu mẫu">
          Dữ liệu mẫu
        </span>
      )}
      <button className="quick-open" type="button" onClick={onFind}>
        <Icon name="search" />
        Tìm nhanh <Key of="find" />
      </button>
    </header>
  );
}

/** Said once after the app closed in the middle of something. */
function CrashNote() {
  const toast = useToast();
  const [crashed, setCrashed] = useState<string[]>([]);
  useEffect(() => {
    api.interrupted().then(setCrashed, () => {});
  }, []);
  if (crashed.length === 0) return null;
  return (
    <div className="crash-note" role="alert">
      <b>Lần trước Torii bị tắt đột ngột khi đang làm:</b>
      <ul>
        {crashed.map((c) => (
          <li key={c}>{c}</li>
        ))}
      </ul>
      <p className="muted small">Chi tiết nằm trong nhật ký. Gửi file torii.log cho người phát triển để tìm lỗi.</p>
      <div className="acts">
        <button className="btn btn-quiet sm" type="button" onClick={() => api.openLogs().catch((e) => toast(errorText(e)))}>
          Mở nhật ký
        </button>
        <button className="btn btn-quiet sm" type="button" onClick={() => setCrashed([])}>
          Đóng
        </button>
      </div>
    </div>
  );
}

/** The video is open; the playlist its link came with is only added when the learner wants it. */
function PlaylistOffer({ importer }: { importer: Importer }) {
  const link = importer.offered;
  if (!link) return null;
  return (
    <div className="crash-note playlist-offer" role="status">
      <b>Link này nằm trong một playlist.</b>
      <p className="muted small">Thêm cả playlist thành một danh sách học? Torii chỉ lấy tên các video, bạn bấm học video nào thì app mới chuẩn bị.</p>
      <div className="acts">
        <button className="btn btn-primary sm" type="button" onClick={() => importer.openPlaylist(link)}>
          Thêm playlist
        </button>
        <button className="btn btn-quiet sm" type="button" onClick={importer.refuseOffer}>
          Bỏ qua
        </button>
      </div>
    </div>
  );
}

/** Files dropped anywhere on the window open as a new Source. */
function DropVeil({ importer, studying }: { importer: Importer; studying: boolean }) {
  const [dragging, setDragging] = useState(false);
  const { open, busy, waiting } = importer;
  useEffect(() => {
    if (!inTauri) return;
    const off = getCurrentWebview().onDragDropEvent((e) => {
      if (e.payload.type === "enter" || e.payload.type === "over") setDragging(true);
      else {
        setDragging(false);
        if (e.payload.type === "drop") open(e.payload.paths);
      }
    });
    return () => {
      off.then((f) => f());
    };
  }, [open]);
  if (!dragging && !busy) return null;
  return (
    <div className="drop-veil" role="status">
      <div className="state">
        {waiting ? (
          <>
            <span className="spinner" aria-hidden="true" />
            <h2>Chưa tải xong {NEEDS[waiting]}</h2>
            <p className="muted">Tải xong app sẽ tự mở {busy}.</p>
            <ModelOffer id={waiting} what={NEEDS[waiting]!} />
            <button className="btn btn-quiet" type="button" onClick={importer.stopWaiting}>
              Để sau
            </button>
          </>
        ) : busy ? (
          <>
            <span className="spinner" aria-hidden="true" />
            <h2>Đang chuẩn bị {busy}</h2>
            <p className="muted">
              {busy === PLAYLIST ? "Đọc tên các video trong playlist. Video nào bạn bấm học thì app mới chuẩn bị." : "Đọc phụ đề, tách câu, chuyển định dạng video nếu cần. Việc này có thể mất vài chục giây."}
            </p>
          </>
        ) : (
          <>
            <Icon name="download" className="ico big" />
            <h2>{studying ? "Thả phụ đề, video hoặc PDF vào đây" : "Thả video, phụ đề hoặc PDF vào đây"}</h2>
            <p className="muted">Video .mp4 .mkv .webm .mov kèm .srt .ass .vtt tiếng Nhật và tiếng Việt, hoặc một file .pdf</p>
          </>
        )}
      </div>
    </div>
  );
}

function Shell({ route }: { route: Route }) {
  const toast = useToast();
  const importer = useImporter(route.name === "study" ? route.id : null);
  const { setDue } = useLibrary();
  const { settings, set } = useSettings();

  // Home and the library show the error next to the box it came from.
  const near = route.name === "home" || route.name === "library" || (route.name === "lists" && !route.id);
  useEffect(() => {
    if (importer.error && !near) toast(importer.error);
  }, [importer.error, near, toast]);

  // Rust says so from the tray and the reminder.
  useEffect(() => onEvent("open-review", () => go({ name: "review" })), []);
  useEffect(() => onEvent<string>("windows-refused", (e) => toast(e)), [toast]);
  useEffect(() => onEvent("window-hidden", hush), []);

  const open = settings.sidebar === "open";
  const toggleSidebar = () => set("sidebar", open ? "closed" : "open");
  useShortcut("sidebar", toggleSidebar);
  const scale = (by: number) => set("ui_scale", String(Math.min(150, Math.max(80, Number(settings.ui_scale) + by))));
  useShortcut("bigger", () => scale(10));
  useShortcut("smaller", () => scale(-10));

  const [finding, setFinding] = useState(false);
  const commands: Command[] = [["Mở file trên máy", "folder", () => chooseFiles(importer)]];
  const studying = route.name === "study";
  return (
    <div className={`app${studying ? " app-study" : open ? "" : " app-narrow"}`}>
      <ShortcutListener />
      <Backdrop />
      <WindowBar />
      {!studying && <Topbar onFind={() => setFinding(true)} />}
      {!studying && <Sidebar at={route.name === "theme" ? "settings" : route.name === "lists" ? "library" : route.name} open={open} onToggle={toggleSidebar} />}
      {/* A new screen starts at its top. */}
      <div className="main" key={route.name === "podcasts" || (route.name === "lists" && route.id) ? href(route) : route.name === "lists" ? "library" : route.name}>
        <AutoDownloadBar />
        {route.name === "home" && <Home importer={importer} />}
        {(route.name === "library" || (route.name === "lists" && !route.id)) && <LibraryScreen importer={importer} lists={route.name === "lists"} />}
        {route.name === "lists" && route.id && <ListScreen id={route.id} importer={importer} />}
        {route.name === "study" && <Study key={`${route.id}-${route.line ?? ""}`} id={route.id} lineId={route.line} list={route.list} importer={importer} />}
        {route.name === "podcasts" && <Podcasts feed={route.feed} />}
        {route.name === "words" && <Words at={route.id} />}
        {route.name === "review" && <Review onDue={setDue} />}
        {route.name === "theme" && <ThemeEditor key={route.id} id={route.id} />}
        {route.name === "settings" && <SettingsScreen tab={route.tab} />}
      </div>
      <QuickFind open={finding} onOpen={() => setFinding(true)} onClose={() => setFinding(false)} commands={commands} />
      <CrashNote />
      <PlaylistOffer importer={importer} />
      <DropVeil importer={importer} studying={studying} />
    </div>
  );
}

function Routed() {
  const route = useRoute();
  return (
    <LibraryProvider at={href(route)}>
      <EpisodesProvider onPodcasts={route.name === "podcasts"}>
        <Shell route={route} />
      </EpisodesProvider>
    </LibraryProvider>
  );
}

export function App() {
  return (
    <ToastProvider>
      <SettingsProvider>
        <IconSprite />
        <Routed />
      </SettingsProvider>
    </ToastProvider>
  );
}
